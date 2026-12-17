//! HADES resource budget, heavy-render concurrency serialization, isolated subprocess
//! execution (`process_group(0)` + `killpg` + optional `systemd-run --user --scope`),
//! and per-stage (`render`, `transcription`, `llm`, `tts`) telemetry.
//!
//! Priority invariant: live streaming (`p9x-stream`) and interactive voice (`qwen3-voice-server`)
//! never acquire the batch heavy-render semaphore and always outrank background batch workers.

use crate::error::{P9xError, P9xResult};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Output, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::process::Command;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

const MAX_RECENT_METRICS: usize = 200;
const MAX_PERCENTILE_WINDOW: usize = 200;
const NO_OUTPUT_SENTINEL: u64 = u64::MAX;

/// Logical pipeline stage for resource telemetry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkerStage {
    Queue,
    Spawn,
    Stt,
    Transcription,
    Llm,
    Tts,
    Render,
    Encode,
    Upload,
    Discovery,
}

impl WorkerStage {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Queue => "queue",
            Self::Spawn => "spawn",
            Self::Stt => "stt",
            Self::Transcription => "transcription",
            Self::Llm => "llm",
            Self::Tts => "tts",
            Self::Render => "render",
            Self::Encode => "encode",
            Self::Upload => "upload",
            Self::Discovery => "discovery",
        }
    }
}

/// Execution runtime responsible for a stage measurement.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum WorkerRuntime {
    #[default]
    Rust,
    Node,
    Python,
    Ffmpeg,
    Chromium,
    ExternalHttp,
}

impl WorkerRuntime {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::Node => "node",
            Self::Python => "python",
            Self::Ffmpeg => "ffmpeg",
            Self::Chromium => "chromium",
            Self::ExternalHttp => "external_http",
        }
    }

    /// Infer the most specific runtime tag from an executable path and its arguments.
    pub fn infer_from_command(program: &Path, args: &[String]) -> Self {
        let bin = program
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if bin.contains("ffmpeg") || bin.contains("ffprobe") {
            return Self::Ffmpeg;
        }
        if bin.contains("chrom") {
            return Self::Chromium;
        }
        if bin.contains("python") || bin.contains("yt-dlp") || bin.contains("yt_dlp") {
            return Self::Python;
        }
        if bin == "node"
            || bin == "nodejs"
            || bin == "npm"
            || bin == "npx"
            || bin.contains("remotion")
        {
            return Self::Node;
        }
        for arg in args.iter().take(4) {
            let lower = arg.to_ascii_lowercase();
            if lower.ends_with(".py") {
                return Self::Python;
            }
            if lower.ends_with(".js") || lower.ends_with(".mjs") || lower.ends_with(".ts") {
                return Self::Node;
            }
        }
        Self::Rust
    }
}

/// Terminal outcome of a stage execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageOutcome {
    Ok,
    Failed,
    Timeout,
    Cancelled,
}

/// Normalized failure or completion classification for a stage execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FailureReason {
    #[default]
    Completed,
    Cancelled,
    Timeout,
    NonzeroExit,
    SpawnError,
    ExternalError,
}

impl FailureReason {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
            Self::Timeout => "timeout",
            Self::NonzeroExit => "nonzero_exit",
            Self::SpawnError => "spawn_error",
            Self::ExternalError => "external_error",
        }
    }
}

/// Isolation backend applied to a spawned batch subprocess.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IsolationMode {
    SystemdScope,
    ProcessGroupNice,
    ProcessGroup,
    InProcess,
}

/// HADES resource budget configuration (tunable via `P9X_*` environment variables).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceBudgetConfig {
    pub max_heavy_renders: usize,
    pub worker_threads_limit: usize,
    pub cpu_weight: u32,
    pub cpu_quota_percent: Option<u32>,
    pub memory_high_mb: u64,
    pub memory_max_mb: u64,
    pub tasks_max: u32,
    pub use_systemd_scope: bool,
}

impl Default for ResourceBudgetConfig {
    fn default() -> Self {
        Self::from_env()
    }
}

impl ResourceBudgetConfig {
    pub fn from_env() -> Self {
        let max_heavy_renders = std::env::var("P9X_MAX_HEAVY_RENDERS")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(1)
            .max(1);
        let worker_threads_limit = std::env::var("P9X_WORKER_THREADS")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(2)
            .clamp(1, 4);
        let cpu_weight = std::env::var("P9X_WORKER_CPU_WEIGHT")
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(20)
            .clamp(1, 100);
        let cpu_quota_percent = std::env::var("P9X_WORKER_CPU_QUOTA_PCT")
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .or(Some(150));
        let memory_high_mb = std::env::var("P9X_WORKER_MEMORY_HIGH_MB")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(2048);
        let memory_max_mb = std::env::var("P9X_WORKER_MEMORY_MAX_MB")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(3072);
        let tasks_max = std::env::var("P9X_WORKER_TASKS_MAX")
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(128);
        let use_systemd_scope = match std::env::var("P9X_USE_SYSTEMD_SCOPE").ok().as_deref() {
            Some("1") | Some("true") | Some("yes") => true,
            Some("0") | Some("false") | Some("no") => false,
            _ => detect_user_systemd_scope_available(),
        };

        Self {
            max_heavy_renders,
            worker_threads_limit,
            cpu_weight,
            cpu_quota_percent,
            memory_high_mb,
            memory_max_mb,
            tasks_max,
            use_systemd_scope,
        }
    }
}

/// Returns true if `systemd-run --user --scope` is likely usable in the current user session.
pub fn detect_user_systemd_scope_available() -> bool {
    #[cfg(not(unix))]
    {
        false
    }
    #[cfg(unix)]
    {
        if !Path::new("/usr/bin/systemd-run").exists() {
            return false;
        }
        let Ok(xdg) = std::env::var("XDG_RUNTIME_DIR") else {
            return false;
        };
        if xdg.trim().is_empty() {
            return false;
        }
        Path::new(&xdg).join("systemd").join("private").exists()
            || Path::new(&xdg).join("bus").exists()
    }
}

/// Telemetry record for a single stage execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StageMetricRecord {
    pub timestamp: String,
    pub stage: WorkerStage,
    #[serde(default)]
    pub runtime: WorkerRuntime,
    pub job_name: String,
    pub duration_ms: u64,
    pub queue_wait_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_to_first_output_ms: Option<u64>,
    #[serde(default)]
    pub external_wait_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_user_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_sys_ms: Option<u64>,
    pub peak_rss_kb: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peak_pss_kb: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temp_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_duration_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rtf: Option<f64>,
    pub exit_code: Option<i32>,
    pub outcome: StageOutcome,
    #[serde(default)]
    pub failure_reason: FailureReason,
    pub isolation_mode: IsolationMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl StageMetricRecord {
    /// Compute real-time factor (`duration_ms / media_duration_ms`) when media duration is positive.
    pub fn compute_rtf(duration_ms: u64, media_duration_ms: Option<u64>) -> Option<f64> {
        let media_ms = media_duration_ms?;
        if media_ms == 0 {
            return None;
        }
        Some(((duration_ms as f64 / media_ms as f64) * 10_000.0).round() / 10_000.0)
    }

    /// Normalize derived fields (`rtf`, `failure_reason`, `external_wait_ms`) before storage.
    pub fn normalized(mut self) -> Self {
        if self.rtf.is_none() {
            self.rtf = Self::compute_rtf(self.duration_ms, self.media_duration_ms);
        }
        if self.external_wait_ms > self.duration_ms {
            self.external_wait_ms = self.duration_ms;
        }
        if self.outcome != StageOutcome::Ok && self.failure_reason == FailureReason::Completed {
            self.failure_reason = match self.outcome {
                StageOutcome::Ok => FailureReason::Completed,
                StageOutcome::Cancelled => FailureReason::Cancelled,
                StageOutcome::Timeout => FailureReason::Timeout,
                StageOutcome::Failed => {
                    if self.runtime == WorkerRuntime::ExternalHttp {
                        FailureReason::ExternalError
                    } else if self.exit_code.is_some() {
                        FailureReason::NonzeroExit
                    } else {
                        FailureReason::SpawnError
                    }
                }
            };
        }
        self
    }
}

/// Aggregated statistics for a single stage (with p50/p95 over a bounded window).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StageAggregate {
    pub count: u64,
    pub ok_count: u64,
    pub failed_count: u64,
    pub timeout_count: u64,
    pub cancelled_count: u64,
    pub total_duration_ms: u64,
    pub avg_duration_ms: u64,
    pub max_duration_ms: u64,
    #[serde(default)]
    pub p50_duration_ms: u64,
    #[serde(default)]
    pub p95_duration_ms: u64,
    #[serde(default)]
    pub p50_queue_wait_ms: u64,
    #[serde(default)]
    pub p95_queue_wait_ms: u64,
    #[serde(default)]
    pub total_external_wait_ms: u64,
    #[serde(default)]
    pub total_local_compute_ms: u64,
    #[serde(default)]
    pub total_cpu_ms: u64,
    #[serde(default)]
    pub total_temp_bytes: u64,
    pub max_peak_rss_kb: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_peak_pss_kb: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p50_peak_rss_kb: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p95_peak_rss_kb: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avg_rtf: Option<f64>,
    #[serde(default)]
    pub failure_reasons: BTreeMap<String, u64>,
}

/// Aggregated statistics for a `(stage, runtime)` pair.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StageRuntimeAggregate {
    pub stage: WorkerStage,
    pub runtime: WorkerRuntime,
    #[serde(flatten)]
    pub stats: StageAggregate,
}

#[derive(Debug, Clone, Default)]
struct PercentileWindow {
    durations_ms: VecDeque<u64>,
    queue_waits_ms: VecDeque<u64>,
    peak_rss_kb: VecDeque<u64>,
    rtf_sum: f64,
    rtf_count: u64,
}

impl PercentileWindow {
    fn push(&mut self, record: &StageMetricRecord) {
        push_bounded(&mut self.durations_ms, record.duration_ms);
        push_bounded(&mut self.queue_waits_ms, record.queue_wait_ms);
        if let Some(rss) = record.peak_rss_kb {
            push_bounded(&mut self.peak_rss_kb, rss);
        }
        if let Some(rtf) = record.rtf {
            self.rtf_sum += rtf;
            self.rtf_count += 1;
        }
    }

    fn apply_to(&self, agg: &mut StageAggregate) {
        agg.p50_duration_ms = percentile_u64(&self.durations_ms, 50).unwrap_or(0);
        agg.p95_duration_ms = percentile_u64(&self.durations_ms, 95).unwrap_or(0);
        agg.p50_queue_wait_ms = percentile_u64(&self.queue_waits_ms, 50).unwrap_or(0);
        agg.p95_queue_wait_ms = percentile_u64(&self.queue_waits_ms, 95).unwrap_or(0);
        agg.p50_peak_rss_kb = percentile_u64(&self.peak_rss_kb, 50);
        agg.p95_peak_rss_kb = percentile_u64(&self.peak_rss_kb, 95);
        agg.avg_rtf = if self.rtf_count > 0 {
            Some(((self.rtf_sum / self.rtf_count as f64) * 10_000.0).round() / 10_000.0)
        } else {
            None
        };
    }
}

fn push_bounded(queue: &mut VecDeque<u64>, value: u64) {
    if queue.len() >= MAX_PERCENTILE_WINDOW {
        queue.pop_front();
    }
    queue.push_back(value);
}

fn percentile_u64(values: &VecDeque<u64>, pct: usize) -> Option<u64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted: Vec<u64> = values.iter().copied().collect();
    sorted.sort_unstable();
    // Nearest-rank percentile: ceil(pct/100 * n) - 1, clamped to [0, n-1].
    let n = sorted.len();
    let rank = (pct * n).div_ceil(100).saturating_sub(1).min(n - 1);
    Some(sorted[rank])
}

fn update_aggregate(agg: &mut StageAggregate, window: &mut PercentileWindow, record: &StageMetricRecord) {
    agg.count += 1;
    match record.outcome {
        StageOutcome::Ok => agg.ok_count += 1,
        StageOutcome::Failed => agg.failed_count += 1,
        StageOutcome::Timeout => agg.timeout_count += 1,
        StageOutcome::Cancelled => agg.cancelled_count += 1,
    }
    agg.total_duration_ms = agg.total_duration_ms.saturating_add(record.duration_ms);
    agg.avg_duration_ms = agg.total_duration_ms / agg.count.max(1);
    agg.max_duration_ms = agg.max_duration_ms.max(record.duration_ms);
    agg.total_external_wait_ms = agg
        .total_external_wait_ms
        .saturating_add(record.external_wait_ms);
    let local_ms = record.duration_ms.saturating_sub(record.external_wait_ms);
    agg.total_local_compute_ms = agg.total_local_compute_ms.saturating_add(local_ms);
    let cpu_ms = record
        .cpu_user_ms
        .unwrap_or(0)
        .saturating_add(record.cpu_sys_ms.unwrap_or(0));
    agg.total_cpu_ms = agg.total_cpu_ms.saturating_add(cpu_ms);
    if let Some(bytes) = record.temp_bytes {
        agg.total_temp_bytes = agg.total_temp_bytes.saturating_add(bytes);
    }
    if let Some(rss) = record.peak_rss_kb {
        agg.max_peak_rss_kb = Some(agg.max_peak_rss_kb.map_or(rss, |cur| cur.max(rss)));
    }
    if let Some(pss) = record.peak_pss_kb {
        agg.max_peak_pss_kb = Some(agg.max_peak_pss_kb.map_or(pss, |cur| cur.max(pss)));
    }
    *agg.failure_reasons
        .entry(record.failure_reason.as_str().to_string())
        .or_insert(0) += 1;
    window.push(record);
    window.apply_to(agg);
}

/// Live heavy-render queue state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenderQueueSnapshot {
    pub max_heavy_renders: usize,
    pub in_flight: usize,
    pub waiting: usize,
    pub max_observed_in_flight: usize,
    pub total_timeouts: u64,
    pub total_cancellations: u64,
}

/// Full JSON-serializable snapshot of the HADES resource budget and stage telemetry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceBudgetSnapshot {
    pub config: ResourceBudgetConfig,
    pub queue: RenderQueueSnapshot,
    pub by_stage: BTreeMap<String, StageAggregate>,
    #[serde(default)]
    pub by_stage_runtime: BTreeMap<String, StageRuntimeAggregate>,
    pub recent: Vec<StageMetricRecord>,
}

/// RAII guard for a heavy-render concurrency permit.
pub struct HeavyRenderPermit {
    _permit: OwnedSemaphorePermit,
    manager: Arc<ResourceBudgetInner>,
    pub queue_wait_ms: u64,
}

impl Drop for HeavyRenderPermit {
    fn drop(&mut self) {
        self.manager.in_flight.fetch_sub(1, Ordering::SeqCst);
    }
}

struct ResourceBudgetInner {
    config: ResourceBudgetConfig,
    semaphore: Arc<Semaphore>,
    in_flight: AtomicUsize,
    waiting: AtomicUsize,
    max_observed_in_flight: AtomicUsize,
    total_timeouts: AtomicU64,
    total_cancellations: AtomicU64,
    metrics: Mutex<VecDeque<StageMetricRecord>>,
    aggregates: Mutex<HashMap<WorkerStage, (StageAggregate, PercentileWindow)>>,
    stage_runtime_aggregates:
        Mutex<HashMap<(WorkerStage, WorkerRuntime), (StageAggregate, PercentileWindow)>>,
}

/// Shared coordinator for HADES heavy-render serialization and stage telemetry.
#[derive(Clone)]
pub struct ResourceBudgetManager {
    inner: Arc<ResourceBudgetInner>,
}

impl ResourceBudgetManager {
    pub fn new(config: ResourceBudgetConfig) -> Self {
        let permits = config.max_heavy_renders.max(1);
        Self {
            inner: Arc::new(ResourceBudgetInner {
                config,
                semaphore: Arc::new(Semaphore::new(permits)),
                in_flight: AtomicUsize::new(0),
                waiting: AtomicUsize::new(0),
                max_observed_in_flight: AtomicUsize::new(0),
                total_timeouts: AtomicU64::new(0),
                total_cancellations: AtomicU64::new(0),
                metrics: Mutex::new(VecDeque::with_capacity(MAX_RECENT_METRICS)),
                aggregates: Mutex::new(HashMap::new()),
                stage_runtime_aggregates: Mutex::new(HashMap::new()),
            }),
        }
    }

    pub fn config(&self) -> &ResourceBudgetConfig {
        &self.inner.config
    }

    /// Acquire a heavy-render slot (default 1 concurrent heavy render on HADES).
    pub async fn acquire_heavy_render(&self) -> P9xResult<HeavyRenderPermit> {
        let started = Instant::now();
        self.inner.waiting.fetch_add(1, Ordering::SeqCst);
        struct WaitDrop<'a>(&'a AtomicUsize);
        impl Drop for WaitDrop<'_> {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }
        let _wait_guard = WaitDrop(&self.inner.waiting);

        let permit = self
            .inner
            .semaphore
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| P9xError::ServiceUnavailable("Semáforo de render cerrado".into()))?;
        drop(_wait_guard);

        let cur = self.inner.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
        let mut prev = self.inner.max_observed_in_flight.load(Ordering::SeqCst);
        while cur > prev {
            match self.inner.max_observed_in_flight.compare_exchange(
                prev,
                cur,
                Ordering::SeqCst,
                Ordering::SeqCst,
            ) {
                Ok(_) => break,
                Err(actual) => prev = actual,
            }
        }

        Ok(HeavyRenderPermit {
            _permit: permit,
            manager: self.inner.clone(),
            queue_wait_ms: started.elapsed().as_millis() as u64,
        })
    }

    /// Record a completed/failed/timed-out/cancelled stage measurement.
    pub fn record_metric(&self, record: StageMetricRecord) {
        let record = record.normalized();
        if record.outcome == StageOutcome::Timeout {
            self.inner.total_timeouts.fetch_add(1, Ordering::SeqCst);
        } else if record.outcome == StageOutcome::Cancelled {
            self.inner.total_cancellations.fetch_add(1, Ordering::SeqCst);
        }

        tracing::info!(
            target: "p9x.resource_budget",
            stage = record.stage.as_str(),
            runtime = record.runtime.as_str(),
            job = %record.job_name,
            duration_ms = record.duration_ms,
            queue_wait_ms = record.queue_wait_ms,
            time_to_first_output_ms = ?record.time_to_first_output_ms,
            external_wait_ms = record.external_wait_ms,
            cpu_user_ms = ?record.cpu_user_ms,
            cpu_sys_ms = ?record.cpu_sys_ms,
            peak_rss_kb = ?record.peak_rss_kb,
            peak_pss_kb = ?record.peak_pss_kb,
            temp_bytes = ?record.temp_bytes,
            rtf = ?record.rtf,
            exit_code = ?record.exit_code,
            outcome = ?record.outcome,
            failure_reason = record.failure_reason.as_str(),
            isolation = ?record.isolation_mode,
            "stage execution recorded"
        );

        {
            let mut agg_map = self.inner.aggregates.lock().unwrap();
            let (agg, window) = agg_map.entry(record.stage).or_default();
            update_aggregate(agg, window, &record);
        }

        {
            let mut sr_map = self.inner.stage_runtime_aggregates.lock().unwrap();
            let (agg, window) = sr_map.entry((record.stage, record.runtime)).or_default();
            update_aggregate(agg, window, &record);
        }

        let mut recent = self.inner.metrics.lock().unwrap();
        if recent.len() >= MAX_RECENT_METRICS {
            recent.pop_front();
        }
        recent.push_back(record);
    }

    /// Measure an async in-process stage (default `rust` runtime).
    pub async fn measure_stage<T, F>(
        &self,
        stage: WorkerStage,
        job_name: impl Into<String>,
        fut: F,
    ) -> P9xResult<T>
    where
        F: std::future::Future<Output = P9xResult<T>>,
    {
        self.measure_stage_with_runtime(stage, WorkerRuntime::Rust, false, job_name, fut)
            .await
    }

    /// Measure an async external-provider HTTP stage (`external_http` runtime),
    /// accounting elapsed wall time explicitly as `external_wait_ms`.
    pub async fn measure_external_stage<T, F>(
        &self,
        stage: WorkerStage,
        job_name: impl Into<String>,
        fut: F,
    ) -> P9xResult<T>
    where
        F: std::future::Future<Output = P9xResult<T>>,
    {
        self.measure_stage_with_runtime(stage, WorkerRuntime::ExternalHttp, true, job_name, fut)
            .await
    }

    /// Measure an async stage with explicit runtime tagging and external-wait classification.
    pub async fn measure_stage_with_runtime<T, F>(
        &self,
        stage: WorkerStage,
        runtime: WorkerRuntime,
        is_external_wait: bool,
        job_name: impl Into<String>,
        fut: F,
    ) -> P9xResult<T>
    where
        F: std::future::Future<Output = P9xResult<T>>,
    {
        let job_name = job_name.into();
        let started = Instant::now();
        let res = fut.await;
        let duration_ms = started.elapsed().as_millis() as u64;
        let (outcome, failure_reason, reason) = match &res {
            Ok(_) => (StageOutcome::Ok, FailureReason::Completed, None),
            Err(e) => {
                let msg = e.to_string();
                let lowered = msg.to_lowercase();
                if lowered.contains("timeout") || lowered.contains("timed out") {
                    (StageOutcome::Timeout, FailureReason::Timeout, Some("timeout".into()))
                } else if is_external_wait || runtime == WorkerRuntime::ExternalHttp {
                    (
                        StageOutcome::Failed,
                        FailureReason::ExternalError,
                        Some("external_error".into()),
                    )
                } else {
                    (StageOutcome::Failed, FailureReason::SpawnError, Some("error".into()))
                }
            }
        };
        let (self_rss, self_pss) = read_self_memory_kb();
        self.record_metric(StageMetricRecord {
            timestamp: Utc::now().to_rfc3339(),
            stage,
            runtime,
            job_name,
            duration_ms,
            queue_wait_ms: 0,
            time_to_first_output_ms: if res.is_ok() { Some(duration_ms) } else { None },
            external_wait_ms: if is_external_wait { duration_ms } else { 0 },
            cpu_user_ms: None,
            cpu_sys_ms: None,
            peak_rss_kb: self_rss,
            peak_pss_kb: self_pss,
            temp_bytes: None,
            media_duration_ms: None,
            rtf: None,
            exit_code: None,
            outcome,
            failure_reason,
            isolation_mode: IsolationMode::InProcess,
            reason,
        });
        res
    }

    /// Export a thread-safe JSON snapshot of queue state, per-stage aggregates,
    /// and per-`(stage, runtime)` p50/p95 aggregates.
    pub fn snapshot(&self) -> ResourceBudgetSnapshot {
        let mut by_stage = BTreeMap::new();
        for stage in [
            WorkerStage::Render,
            WorkerStage::Transcription,
            WorkerStage::Llm,
            WorkerStage::Tts,
        ] {
            by_stage.insert(stage.as_str().to_string(), StageAggregate::default());
        }
        {
            let agg = self.inner.aggregates.lock().unwrap();
            for (stage, (stats, _window)) in agg.iter() {
                by_stage.insert(stage.as_str().to_string(), stats.clone());
            }
        }
        let mut by_stage_runtime = BTreeMap::new();
        {
            let sr = self.inner.stage_runtime_aggregates.lock().unwrap();
            for ((stage, runtime), (stats, _window)) in sr.iter() {
                let key = format!("{}:{}", stage.as_str(), runtime.as_str());
                by_stage_runtime.insert(
                    key,
                    StageRuntimeAggregate {
                        stage: *stage,
                        runtime: *runtime,
                        stats: stats.clone(),
                    },
                );
            }
        }
        let recent = self.inner.metrics.lock().unwrap().iter().cloned().collect();
        ResourceBudgetSnapshot {
            config: self.inner.config.clone(),
            queue: RenderQueueSnapshot {
                max_heavy_renders: self.inner.config.max_heavy_renders,
                in_flight: self.inner.in_flight.load(Ordering::SeqCst),
                waiting: self.inner.waiting.load(Ordering::SeqCst),
                max_observed_in_flight: self.inner.max_observed_in_flight.load(Ordering::SeqCst),
                total_timeouts: self.inner.total_timeouts.load(Ordering::SeqCst),
                total_cancellations: self.inner.total_cancellations.load(Ordering::SeqCst),
            },
            by_stage,
            by_stage_runtime,
            recent,
        }
    }
}

static GLOBAL_BUDGET: OnceLock<ResourceBudgetManager> = OnceLock::new();

/// Process-wide HADES resource budget manager.
pub fn global_resource_budget() -> &'static ResourceBudgetManager {
    GLOBAL_BUDGET.get_or_init(|| ResourceBudgetManager::new(ResourceBudgetConfig::from_env()))
}

/// Apply standard HADES thread-cap environment variables to any batch worker command.
pub fn apply_worker_thread_env(cmd: &mut Command, threads_limit: usize) {
    let val = threads_limit.max(1).to_string();
    cmd.env("OMP_NUM_THREADS", &val)
        .env("OPENBLAS_NUM_THREADS", &val)
        .env("MKL_NUM_THREADS", &val)
        .env("NUMEXPR_NUM_THREADS", &val)
        .env("RAYON_NUM_THREADS", &val)
        .env("P9X_WORKER_THREADS", &val);
}

/// Kill an entire Unix process group (`-pgid`) with `SIGTERM` followed by `SIGKILL`.
/// Safe to invoke from `Drop` or async timeout handlers; never relies on `PR_SET_PDEATHSIG`.
pub fn terminate_process_group(pgid: u32, scope_unit: Option<&str>) {
    #[cfg(unix)]
    {
        let target = format!("-{pgid}");
        let _ = std::process::Command::new("/bin/kill")
            .args(["-TERM", &target])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        std::thread::sleep(Duration::from_millis(80));
        let _ = std::process::Command::new("/bin/kill")
            .args(["-KILL", &target])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if let Some(unit) = scope_unit {
            let _ = std::process::Command::new("/usr/bin/systemctl")
                .args(["--user", "kill", "-s", "KILL", unit])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            let _ = std::process::Command::new("/usr/bin/systemctl")
                .args(["--user", "stop", unit])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (pgid, scope_unit);
    }
}

struct CancelMetricContext {
    manager: ResourceBudgetManager,
    stage: WorkerStage,
    runtime: WorkerRuntime,
    job_name: String,
    started: Instant,
    queue_wait_ms: u64,
    isolation_mode: IsolationMode,
    sampler_state: Option<Arc<ProcessGroupSamplerState>>,
    first_output_ms: Option<Arc<AtomicU64>>,
    temp_dir: Option<PathBuf>,
    media_duration_ms: Option<u64>,
    external_wait_ms: u64,
}

/// RAII guard that kills the entire process group (and optional systemd scope) on drop
/// unless explicitly disarmed after clean completion.
pub struct ProcessTreeGuard {
    pgid: Option<u32>,
    scope_unit: Option<String>,
    disarmed: bool,
    on_cancel: Option<CancelMetricContext>,
}

impl ProcessTreeGuard {
    pub fn new(pgid: Option<u32>, scope_unit: Option<String>) -> Self {
        Self {
            pgid,
            scope_unit,
            disarmed: false,
            on_cancel: None,
        }
    }

    pub fn with_cancel_metric(
        mut self,
        manager: ResourceBudgetManager,
        stage: WorkerStage,
        job_name: String,
        started: Instant,
        queue_wait_ms: u64,
        isolation_mode: IsolationMode,
    ) -> Self {
        self.on_cancel = Some(CancelMetricContext {
            manager,
            stage,
            runtime: WorkerRuntime::Rust,
            job_name,
            started,
            queue_wait_ms,
            isolation_mode,
            sampler_state: None,
            first_output_ms: None,
            temp_dir: None,
            media_duration_ms: None,
            external_wait_ms: 0,
        });
        self
    }

    pub fn with_cancel_runtime(mut self, runtime: WorkerRuntime) -> Self {
        if let Some(ref mut ctx) = self.on_cancel {
            ctx.runtime = runtime;
        }
        self
    }

    pub fn with_cancel_sampler(mut self, sampler_state: Arc<ProcessGroupSamplerState>) -> Self {
        if let Some(ref mut ctx) = self.on_cancel {
            ctx.sampler_state = Some(sampler_state);
        }
        self
    }

    fn with_cancel_telemetry(
        mut self,
        first_output_ms: Option<Arc<AtomicU64>>,
        temp_dir: Option<PathBuf>,
        media_duration_ms: Option<u64>,
        external_wait_ms: u64,
    ) -> Self {
        if let Some(ref mut ctx) = self.on_cancel {
            ctx.first_output_ms = first_output_ms;
            ctx.temp_dir = temp_dir;
            ctx.media_duration_ms = media_duration_ms;
            ctx.external_wait_ms = external_wait_ms;
        }
        self
    }

    pub fn disarm(&mut self) {
        self.disarmed = true;
    }

    pub fn terminate_now(&mut self) {
        if let Some(pgid) = self.pgid.take() {
            terminate_process_group(pgid, self.scope_unit.as_deref());
        }
        self.disarmed = true;
    }
}

impl Drop for ProcessTreeGuard {
    fn drop(&mut self) {
        if !self.disarmed {
            if let Some(pgid) = self.pgid.take() {
                terminate_process_group(pgid, self.scope_unit.as_deref());
            }
            if let Some(ctx) = self.on_cancel.take() {
                let sampled = ctx
                    .sampler_state
                    .as_deref()
                    .map(ProcessGroupSamplerState::snapshot)
                    .unwrap_or_default();
                let time_to_first_output_ms = ctx.first_output_ms.and_then(|v| {
                    let ms = v.load(Ordering::Relaxed);
                    (ms != NO_OUTPUT_SENTINEL).then_some(ms)
                });
                let temp_bytes = ctx.temp_dir.as_deref().and_then(dir_size_bytes);
                let duration_ms = ctx.started.elapsed().as_millis() as u64;
                ctx.manager.record_metric(StageMetricRecord {
                    timestamp: Utc::now().to_rfc3339(),
                    stage: ctx.stage,
                    runtime: ctx.runtime,
                    job_name: ctx.job_name,
                    duration_ms,
                    queue_wait_ms: ctx.queue_wait_ms,
                    time_to_first_output_ms,
                    external_wait_ms: ctx.external_wait_ms,
                    cpu_user_ms: sampled.cpu_user_ms,
                    cpu_sys_ms: sampled.cpu_sys_ms,
                    peak_rss_kb: sampled.peak_rss_kb,
                    peak_pss_kb: sampled.peak_pss_kb,
                    temp_bytes,
                    media_duration_ms: ctx.media_duration_ms,
                    rtf: StageMetricRecord::compute_rtf(duration_ms, ctx.media_duration_ms),
                    exit_code: None,
                    outcome: StageOutcome::Cancelled,
                    failure_reason: FailureReason::Cancelled,
                    isolation_mode: ctx.isolation_mode,
                    reason: Some("future_dropped".into()),
                });
            }
        }
    }
}

/// Specification for running an isolated batch subprocess under the HADES resource budget.
#[derive(Debug, Clone)]
pub struct IsolatedCommandSpec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub current_dir: Option<PathBuf>,
    pub env: Vec<(String, String)>,
    pub stage: WorkerStage,
    pub runtime: WorkerRuntime,
    pub job_name: String,
    pub timeout: Duration,
    /// When true, serializes execution through the heavy-render semaphore (default 1).
    pub heavy_render: bool,
    /// When true, lowers CPU/IO scheduling priority (`systemd-run` / `nice` + `ionice`).
    pub low_priority: bool,
    /// Capture stdout/stderr (otherwise redirected to `/dev/null`).
    pub capture_output: bool,
    /// Optional working/temp directory measured at completion for `temp_bytes`.
    pub temp_dir: Option<PathBuf>,
    /// Optional media duration in milliseconds for automatic RTF calculation.
    pub media_duration_ms: Option<u64>,
    /// External wait milliseconds attributed to remote providers (default 0 for local workers).
    pub external_wait_ms: u64,
}

impl IsolatedCommandSpec {
    pub fn new(
        program: impl Into<PathBuf>,
        args: Vec<String>,
        stage: WorkerStage,
        job_name: impl Into<String>,
        timeout: Duration,
    ) -> Self {
        let program = program.into();
        let runtime = WorkerRuntime::infer_from_command(&program, &args);
        Self {
            program,
            args,
            current_dir: None,
            env: Vec::new(),
            stage,
            runtime,
            job_name: job_name.into(),
            timeout,
            heavy_render: matches!(stage, WorkerStage::Render | WorkerStage::Encode),
            low_priority: true,
            capture_output: false,
            temp_dir: None,
            media_duration_ms: None,
            external_wait_ms: 0,
        }
    }

    pub fn with_runtime(mut self, runtime: WorkerRuntime) -> Self {
        self.runtime = runtime;
        self
    }

    pub fn with_temp_dir(mut self, temp_dir: impl Into<PathBuf>) -> Self {
        self.temp_dir = Some(temp_dir.into());
        self
    }

    pub fn with_media_duration_ms(mut self, media_duration_ms: u64) -> Self {
        self.media_duration_ms = Some(media_duration_ms);
        self
    }

    pub fn with_external_wait_ms(mut self, external_wait_ms: u64) -> Self {
        self.external_wait_ms = external_wait_ms;
        self
    }
}

/// Output and telemetry from an isolated subprocess execution.
#[derive(Debug, Clone)]
pub struct IsolatedCommandResult {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub runtime: WorkerRuntime,
    pub duration_ms: u64,
    pub queue_wait_ms: u64,
    pub time_to_first_output_ms: Option<u64>,
    pub external_wait_ms: u64,
    pub cpu_user_ms: Option<u64>,
    pub cpu_sys_ms: Option<u64>,
    pub peak_rss_kb: Option<u64>,
    pub peak_pss_kb: Option<u64>,
    pub temp_bytes: Option<u64>,
    pub rtf: Option<f64>,
    pub isolation_mode: IsolationMode,
}

/// Build an isolated `tokio::process::Command` applying `process_group(0)`, thread caps,
/// and optional `systemd-run --user --scope` or `nice`/`ionice` wrappers.
pub fn build_isolated_command(
    spec: &IsolatedCommandSpec,
    config: &ResourceBudgetConfig,
) -> (Command, IsolationMode, Option<String>) {
    let mut scope_unit: Option<String> = None;
    let (mut cmd, mode) = if spec.low_priority && config.use_systemd_scope {
        let unit = format!("p9x-worker-{}.scope", uuid::Uuid::new_v4().simple());
        let mut c = Command::new("/usr/bin/systemd-run");
        c.args([
            "--user",
            "--scope",
            "--quiet",
            &format!("--unit={unit}"),
            &format!("--property=CPUWeight={}", config.cpu_weight),
            &format!("--property=MemoryHigh={}M", config.memory_high_mb),
            &format!("--property=MemoryMax={}M", config.memory_max_mb),
            &format!("--property=TasksMax={}", config.tasks_max),
        ]);
        if let Some(quota) = config.cpu_quota_percent {
            c.arg(format!("--property=CPUQuota={quota}%"));
        }
        c.arg("--").arg(&spec.program).args(&spec.args);
        scope_unit = Some(unit);
        (c, IsolationMode::SystemdScope)
    } else if spec.low_priority && Path::new("/usr/bin/nice").exists() {
        let mut c = Command::new("/usr/bin/nice");
        c.args(["-n", "15"]);
        if Path::new("/usr/bin/ionice").exists() {
            c.args(["/usr/bin/ionice", "-c", "3"]);
        }
        c.arg(&spec.program).args(&spec.args);
        (c, IsolationMode::ProcessGroupNice)
    } else {
        let mut c = Command::new(&spec.program);
        c.args(&spec.args);
        (c, IsolationMode::ProcessGroup)
    };

    if let Some(ref dir) = spec.current_dir {
        cmd.current_dir(dir);
    }
    apply_worker_thread_env(&mut cmd, config.worker_threads_limit);
    for (k, v) in &spec.env {
        cmd.env(k, v);
    }
    cmd.stdin(Stdio::null()).kill_on_drop(true);
    if spec.capture_output {
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    } else {
        cmd.stdout(Stdio::null()).stderr(Stdio::null());
    }
    #[cfg(unix)]
    {
        cmd.process_group(0);
    }

    (cmd, mode, scope_unit)
}

/// Execute a subprocess under the given `ResourceBudgetManager` with guaranteed process-tree
/// cleanup on timeout or cancellation, plus per-stage duration, CPU, PSS/RSS, first-output
/// latency, temp bytes and RTF telemetry.
pub async fn run_isolated_command_with_manager(
    manager: &ResourceBudgetManager,
    spec: IsolatedCommandSpec,
) -> P9xResult<IsolatedCommandResult> {
    let _permit = if spec.heavy_render {
        Some(manager.acquire_heavy_render().await?)
    } else {
        None
    };
    let queue_wait_ms = _permit.as_ref().map_or(0, |p| p.queue_wait_ms);

    let (mut cmd, isolation_mode, scope_unit) = build_isolated_command(&spec, manager.config());
    let started = Instant::now();
    let mut child = cmd.spawn().map_err(|e| {
        let duration_ms = started.elapsed().as_millis() as u64;
        manager.record_metric(StageMetricRecord {
            timestamp: Utc::now().to_rfc3339(),
            stage: spec.stage,
            runtime: spec.runtime,
            job_name: spec.job_name.clone(),
            duration_ms,
            queue_wait_ms,
            time_to_first_output_ms: None,
            external_wait_ms: spec.external_wait_ms,
            cpu_user_ms: None,
            cpu_sys_ms: None,
            peak_rss_kb: None,
            peak_pss_kb: None,
            temp_bytes: spec.temp_dir.as_deref().and_then(dir_size_bytes),
            media_duration_ms: spec.media_duration_ms,
            rtf: StageMetricRecord::compute_rtf(duration_ms, spec.media_duration_ms),
            exit_code: None,
            outcome: StageOutcome::Failed,
            failure_reason: FailureReason::SpawnError,
            isolation_mode,
            reason: Some("spawn_failed".into()),
        });
        P9xError::ServiceUnavailable(format!(
            "No se pudo iniciar {} ({}): {e}",
            spec.job_name,
            spec.program.display()
        ))
    })?;

    let child_pid = child.id();
    let sampler = child_pid.map(ProcessGroupSampler::start);
    let first_output_ms = Arc::new(AtomicU64::new(NO_OUTPUT_SENTINEL));

    let mut tree_guard = ProcessTreeGuard::new(child_pid, scope_unit.clone())
        .with_cancel_metric(
            manager.clone(),
            spec.stage,
            spec.job_name.clone(),
            started,
            queue_wait_ms,
            isolation_mode,
        )
        .with_cancel_runtime(spec.runtime)
        .with_cancel_telemetry(
            Some(first_output_ms.clone()),
            spec.temp_dir.clone(),
            spec.media_duration_ms,
            spec.external_wait_ms,
        );
    if let Some(ref s) = sampler {
        tree_guard = tree_guard.with_cancel_sampler(s.state());
    }

    // Spawn stdout/stderr readers concurrently when capturing output so pipes never deadlock,
    // recording `time_to_first_output_ms` on the first non-empty chunk while keeping `&mut child`
    // for explicit kill + wait on timeout.
    let stdout_task = child.stdout.take().map(|mut out| {
        let first_out = first_output_ms.clone();
        tokio::spawn(async move {
            let mut buf = Vec::new();
            let mut chunk = [0_u8; 4096];
            loop {
                match tokio::io::AsyncReadExt::read(&mut out, &mut chunk).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if first_out.load(Ordering::Relaxed) == NO_OUTPUT_SENTINEL
                            && chunk[..n].iter().any(|b| !b.is_ascii_whitespace())
                        {
                            let _ = first_out.compare_exchange(
                                NO_OUTPUT_SENTINEL,
                                started.elapsed().as_millis() as u64,
                                Ordering::Relaxed,
                                Ordering::Relaxed,
                            );
                        }
                        buf.extend_from_slice(&chunk[..n]);
                    }
                }
            }
            buf
        })
    });
    let stderr_task = child.stderr.take().map(|mut err| {
        let first_out = first_output_ms.clone();
        tokio::spawn(async move {
            let mut buf = Vec::new();
            let mut chunk = [0_u8; 4096];
            loop {
                match tokio::io::AsyncReadExt::read(&mut err, &mut chunk).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if first_out.load(Ordering::Relaxed) == NO_OUTPUT_SENTINEL
                            && chunk[..n].iter().any(|b| !b.is_ascii_whitespace())
                        {
                            let _ = first_out.compare_exchange(
                                NO_OUTPUT_SENTINEL,
                                started.elapsed().as_millis() as u64,
                                Ordering::Relaxed,
                                Ordering::Relaxed,
                            );
                        }
                        buf.extend_from_slice(&chunk[..n]);
                    }
                }
            }
            buf
        })
    });

    let wait_res = tokio::time::timeout(spec.timeout, child.wait()).await;

    let sampled = sampler.map(ProcessGroupSampler::finish).unwrap_or_default();
    let temp_bytes = spec.temp_dir.as_deref().and_then(dir_size_bytes);

    match wait_res {
        Ok(Ok(status)) => {
            // Reap any lingering grandchildren in the process group after leader exit.
            if let Some(pgid) = child_pid {
                terminate_process_group(pgid, scope_unit.as_deref());
            }
            tree_guard.disarm();

            let stdout = match stdout_task {
                Some(h) => tokio::time::timeout(Duration::from_secs(2), h)
                    .await
                    .ok()
                    .and_then(|r| r.ok())
                    .unwrap_or_default(),
                None => Vec::new(),
            };
            let stderr = match stderr_task {
                Some(h) => tokio::time::timeout(Duration::from_secs(2), h)
                    .await
                    .ok()
                    .and_then(|r| r.ok())
                    .unwrap_or_default(),
                None => Vec::new(),
            };

            let ttfo = {
                let v = first_output_ms.load(Ordering::Relaxed);
                (v != NO_OUTPUT_SENTINEL).then_some(v)
            };
            let duration_ms = started.elapsed().as_millis() as u64;
            let rtf = StageMetricRecord::compute_rtf(duration_ms, spec.media_duration_ms);
            let (outcome, failure_reason) = if status.success() {
                (StageOutcome::Ok, FailureReason::Completed)
            } else {
                (StageOutcome::Failed, FailureReason::NonzeroExit)
            };
            manager.record_metric(StageMetricRecord {
                timestamp: Utc::now().to_rfc3339(),
                stage: spec.stage,
                runtime: spec.runtime,
                job_name: spec.job_name,
                duration_ms,
                queue_wait_ms,
                time_to_first_output_ms: ttfo,
                external_wait_ms: spec.external_wait_ms,
                cpu_user_ms: sampled.cpu_user_ms,
                cpu_sys_ms: sampled.cpu_sys_ms,
                peak_rss_kb: sampled.peak_rss_kb,
                peak_pss_kb: sampled.peak_pss_kb,
                temp_bytes,
                media_duration_ms: spec.media_duration_ms,
                rtf,
                exit_code: status.code(),
                outcome,
                failure_reason,
                isolation_mode,
                reason: if status.success() {
                    None
                } else {
                    Some(format!("exit_{:?}", status.code()))
                },
            });

            Ok(IsolatedCommandResult {
                status,
                stdout,
                stderr,
                runtime: spec.runtime,
                duration_ms,
                queue_wait_ms,
                time_to_first_output_ms: ttfo,
                external_wait_ms: spec.external_wait_ms,
                cpu_user_ms: sampled.cpu_user_ms,
                cpu_sys_ms: sampled.cpu_sys_ms,
                peak_rss_kb: sampled.peak_rss_kb,
                peak_pss_kb: sampled.peak_pss_kb,
                temp_bytes,
                rtf,
                isolation_mode,
            })
        }
        Ok(Err(e)) => {
            tree_guard.terminate_now();
            let _ = child.wait().await;
            let ttfo = {
                let v = first_output_ms.load(Ordering::Relaxed);
                (v != NO_OUTPUT_SENTINEL).then_some(v)
            };
            let duration_ms = started.elapsed().as_millis() as u64;
            manager.record_metric(StageMetricRecord {
                timestamp: Utc::now().to_rfc3339(),
                stage: spec.stage,
                runtime: spec.runtime,
                job_name: spec.job_name.clone(),
                duration_ms,
                queue_wait_ms,
                time_to_first_output_ms: ttfo,
                external_wait_ms: spec.external_wait_ms,
                cpu_user_ms: sampled.cpu_user_ms,
                cpu_sys_ms: sampled.cpu_sys_ms,
                peak_rss_kb: sampled.peak_rss_kb,
                peak_pss_kb: sampled.peak_pss_kb,
                temp_bytes,
                media_duration_ms: spec.media_duration_ms,
                rtf: StageMetricRecord::compute_rtf(duration_ms, spec.media_duration_ms),
                exit_code: None,
                outcome: StageOutcome::Failed,
                failure_reason: FailureReason::SpawnError,
                isolation_mode,
                reason: Some("wait_error".into()),
            });
            Err(P9xError::Internal(format!(
                "{} wait failed: {e}",
                spec.job_name
            )))
        }
        Err(_) => {
            tree_guard.terminate_now();
            let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
            let ttfo = {
                let v = first_output_ms.load(Ordering::Relaxed);
                (v != NO_OUTPUT_SENTINEL).then_some(v)
            };
            let duration_ms = started.elapsed().as_millis() as u64;
            manager.record_metric(StageMetricRecord {
                timestamp: Utc::now().to_rfc3339(),
                stage: spec.stage,
                runtime: spec.runtime,
                job_name: spec.job_name.clone(),
                duration_ms,
                queue_wait_ms,
                time_to_first_output_ms: ttfo,
                external_wait_ms: spec.external_wait_ms,
                cpu_user_ms: sampled.cpu_user_ms,
                cpu_sys_ms: sampled.cpu_sys_ms,
                peak_rss_kb: sampled.peak_rss_kb,
                peak_pss_kb: sampled.peak_pss_kb,
                temp_bytes,
                media_duration_ms: spec.media_duration_ms,
                rtf: StageMetricRecord::compute_rtf(duration_ms, spec.media_duration_ms),
                exit_code: None,
                outcome: StageOutcome::Timeout,
                failure_reason: FailureReason::Timeout,
                isolation_mode,
                reason: Some(format!("timeout_{}s", spec.timeout.as_secs())),
            });
            Err(P9xError::ServiceUnavailable(format!(
                "{} excedió el timeout de {}s",
                spec.job_name,
                spec.timeout.as_secs()
            )))
        }
    }
}

/// Convenience wrapper using the process-wide HADES `ResourceBudgetManager`.
pub async fn run_isolated_command(spec: IsolatedCommandSpec) -> P9xResult<IsolatedCommandResult> {
    run_isolated_command_with_manager(global_resource_budget(), spec).await
}

/// Helper to convert `IsolatedCommandResult` to `std::process::Output` when needed.
impl From<IsolatedCommandResult> for Output {
    fn from(res: IsolatedCommandResult) -> Self {
        Self {
            status: res.status,
            stdout: res.stdout,
            stderr: res.stderr,
        }
    }
}

/// Point-in-time resource sample across all processes belonging to a Unix process group.
#[derive(Debug, Clone, Copy, Default)]
pub struct ProcessGroupSample {
    pub rss_kb: u64,
    pub pss_kb: Option<u64>,
    pub cpu_user_ms: u64,
    pub cpu_sys_ms: u64,
}

/// Final peak/cumulative summary collected by a `ProcessGroupSampler`.
#[derive(Debug, Clone, Copy, Default)]
pub struct ProcessGroupSummary {
    pub peak_rss_kb: Option<u64>,
    pub peak_pss_kb: Option<u64>,
    pub cpu_user_ms: Option<u64>,
    pub cpu_sys_ms: Option<u64>,
}

/// Lock-free atomic accumulator shared between the background `/proc` sampler and `ProcessTreeGuard`.
#[derive(Debug, Default)]
pub struct ProcessGroupSamplerState {
    peak_rss_kb: AtomicU64,
    peak_pss_kb: AtomicU64,
    has_pss: AtomicBool,
    cpu_user_ms: AtomicU64,
    cpu_sys_ms: AtomicU64,
    has_cpu: AtomicBool,
}

impl ProcessGroupSamplerState {
    fn record_sample(&self, sample: ProcessGroupSample) {
        if sample.rss_kb > 0 {
            self.peak_rss_kb.fetch_max(sample.rss_kb, Ordering::Relaxed);
        }
        if let Some(pss) = sample.pss_kb
            && pss > 0
        {
            self.peak_pss_kb.fetch_max(pss, Ordering::Relaxed);
            self.has_pss.store(true, Ordering::Relaxed);
        }
        self.cpu_user_ms
            .fetch_max(sample.cpu_user_ms, Ordering::Relaxed);
        self.cpu_sys_ms
            .fetch_max(sample.cpu_sys_ms, Ordering::Relaxed);
        self.has_cpu.store(true, Ordering::Relaxed);
    }

    pub fn snapshot(&self) -> ProcessGroupSummary {
        let rss = self.peak_rss_kb.load(Ordering::Relaxed);
        let pss = self.peak_pss_kb.load(Ordering::Relaxed);
        let has_cpu = self.has_cpu.load(Ordering::Relaxed);
        ProcessGroupSummary {
            peak_rss_kb: (rss > 0).then_some(rss),
            peak_pss_kb: (self.has_pss.load(Ordering::Relaxed) && pss > 0).then_some(pss),
            cpu_user_ms: has_cpu.then(|| self.cpu_user_ms.load(Ordering::Relaxed)),
            cpu_sys_ms: has_cpu.then(|| self.cpu_sys_ms.load(Ordering::Relaxed)),
        }
    }
}

/// Background `/proc` sampler for an isolated subprocess tree (`pgid`).
/// Takes an immediate synchronous sample on `start` so short-lived processes still report RSS/PSS/CPU.
pub struct ProcessGroupSampler {
    pgid: u32,
    state: Arc<ProcessGroupSamplerState>,
    handle: tokio::task::JoinHandle<()>,
}

impl ProcessGroupSampler {
    pub fn start(pgid: u32) -> Self {
        let state = Arc::new(ProcessGroupSamplerState::default());
        // Immediate synchronous sample right after spawn to catch short-lived subprocesses.
        if let Some(sample) = sample_pgroup_resources(pgid) {
            state.record_sample(sample);
        }
        let state_clone = state.clone();
        let handle = tokio::spawn(async move {
            let mut tick: u32 = 0;
            loop {
                let delay_ms = if tick < 10 { 20 } else { 50 };
                tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                tick = tick.saturating_add(1);
                if let Some(sample) = sample_pgroup_resources(pgid) {
                    state_clone.record_sample(sample);
                }
            }
        });
        Self {
            pgid,
            state,
            handle,
        }
    }

    pub fn state(&self) -> Arc<ProcessGroupSamplerState> {
        self.state.clone()
    }

    pub fn finish(self) -> ProcessGroupSummary {
        self.handle.abort();
        if let Some(sample) = sample_pgroup_resources(self.pgid) {
            self.state.record_sample(sample);
        }
        self.state.snapshot()
    }
}

/// Sample total RSS, PSS (in KiB) and CPU user/sys time (in ms) across all Linux processes
/// belonging to process group `pgid`.
pub fn sample_pgroup_resources(pgid: u32) -> Option<ProcessGroupSample> {
    #[cfg(not(target_os = "linux"))]
    {
        let _ = pgid;
        None
    }
    #[cfg(target_os = "linux")]
    {
        let mut total_rss_kb: u64 = 0;
        let mut total_pss_kb: u64 = 0;
        let mut any_pss = false;
        let mut total_cpu_user_ms: u64 = 0;
        let mut total_cpu_sys_ms: u64 = 0;
        let mut found = false;

        let entries = std::fs::read_dir("/proc").ok()?;
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name_str) = name.to_str() else {
                continue;
            };
            if !name_str.bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            let Ok(pid) = name_str.parse::<u32>() else {
                continue;
            };
            let proc_dir = entry.path();
            let Ok(stat) = std::fs::read_to_string(proc_dir.join("stat")) else {
                continue;
            };
            let Some((pgrp, utime_ms, stime_ms)) = parse_proc_stat_pgrp_and_cpu(&stat) else {
                continue;
            };
            if pgrp != pgid && pid != pgid {
                continue;
            }
            found = true;
            total_cpu_user_ms = total_cpu_user_ms.saturating_add(utime_ms);
            total_cpu_sys_ms = total_cpu_sys_ms.saturating_add(stime_ms);

            if let Some((rss_kb, pss_kb)) = read_proc_memory_kb(&proc_dir) {
                total_rss_kb = total_rss_kb.saturating_add(rss_kb);
                if let Some(pss) = pss_kb {
                    total_pss_kb = total_pss_kb.saturating_add(pss);
                    any_pss = true;
                }
            }
        }
        if found {
            Some(ProcessGroupSample {
                rss_kb: total_rss_kb,
                pss_kb: any_pss.then_some(total_pss_kb),
                cpu_user_ms: total_cpu_user_ms,
                cpu_sys_ms: total_cpu_sys_ms,
            })
        } else {
            None
        }
    }
}

/// Sample total RSS (in KiB) of all Linux processes belonging to process group `pgid`.
pub fn sample_pgroup_rss_kb(pgid: u32) -> Option<u64> {
    sample_pgroup_resources(pgid).map(|s| s.rss_kb)
}

#[cfg(target_os = "linux")]
fn parse_proc_stat_pgrp_and_cpu(stat: &str) -> Option<(u32, u64, u64)> {
    // Fields after the last `)`:
    // 0:state 1:ppid 2:pgrp 3:session 4:tty_nr 5:tpgid 6:flags
    // 7:minflt 8:cminflt 9:majflt 10:cmajflt 11:utime 12:stime 13:cutime 14:cstime
    let rparen = stat.rfind(')')?;
    let rest = stat.get(rparen + 2..)?;
    let mut fields = rest.split_whitespace();
    let _state = fields.next()?;
    let _ppid = fields.next()?;
    let pgrp = fields.next()?.parse::<u32>().ok()?;
    for _ in 0..8 {
        fields.next()?;
    }
    let utime: u64 = fields.next()?.parse().ok()?;
    let stime: u64 = fields.next()?.parse().ok()?;
    let cutime: u64 = fields.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    let cstime: u64 = fields.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    // Standard Linux USER_HZ = 100 ticks/sec => 10 ms per tick.
    const MS_PER_TICK: u64 = 10;
    let user_ms = utime.saturating_add(cutime).saturating_mul(MS_PER_TICK);
    let sys_ms = stime.saturating_add(cstime).saturating_mul(MS_PER_TICK);
    Some((pgrp, user_ms, sys_ms))
}

#[cfg(target_os = "linux")]
fn read_proc_memory_kb(proc_dir: &Path) -> Option<(u64, Option<u64>)> {
    if let Ok(rollup) = std::fs::read_to_string(proc_dir.join("smaps_rollup")) {
        let rss = parse_kb_field(&rollup, "Rss:");
        let pss = parse_kb_field(&rollup, "Pss:");
        if let Some(rss_kb) = rss {
            return Some((rss_kb, pss));
        }
    }
    if let Ok(status_text) = std::fs::read_to_string(proc_dir.join("status"))
        && let Some(rss_kb) = parse_kb_field(&status_text, "VmRSS:")
    {
        return Some((rss_kb, None));
    }
    if let Ok(statm) = std::fs::read_to_string(proc_dir.join("statm")) {
        // statm fields: size resident shared text lib data dt (in 4 KiB pages on x86_64)
        let resident_pages = statm
            .split_whitespace()
            .nth(1)
            .and_then(|v| v.parse::<u64>().ok())?;
        return Some((resident_pages.saturating_mul(4), None));
    }
    None
}

fn read_self_memory_kb() -> (Option<u64>, Option<u64>) {
    #[cfg(target_os = "linux")]
    {
        match read_proc_memory_kb(Path::new("/proc/self")) {
            Some((rss, pss)) => (Some(rss), pss),
            None => (None, None),
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        (None, None)
    }
}

#[cfg(target_os = "linux")]
fn parse_kb_field(text: &str, prefix: &str) -> Option<u64> {
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix(prefix) {
            return rest.split_whitespace().next().and_then(|v| v.parse().ok());
        }
    }
    None
}

/// Recursively measure total bytes of regular files under `path` (bounded traversal).
pub fn dir_size_bytes(path: &Path) -> Option<u64> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.is_file() {
        return Some(meta.len());
    }
    if !meta.is_dir() {
        return None;
    }
    let mut total: u64 = 0;
    let mut stack: Vec<(PathBuf, usize)> = vec![(path.to_path_buf(), 0)];
    let mut visited: usize = 0;
    const MAX_DEPTH: usize = 8;
    const MAX_ENTRIES: usize = 4096;

    while let Some((dir, depth)) = stack.pop() {
        if depth > MAX_DEPTH || visited >= MAX_ENTRIES {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            visited += 1;
            if visited > MAX_ENTRIES {
                break;
            }
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_file() {
                if let Ok(m) = entry.metadata() {
                    total = total.saturating_add(m.len());
                }
            } else if ft.is_dir() && !ft.is_symlink() {
                stack.push((entry.path(), depth + 1));
            }
        }
    }
    Some(total)
}

/// Check whether a process ID is currently alive on Unix (`kill -0`).
pub fn is_pid_alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        std::process::Command::new("/bin/kill")
            .args(["-0", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_budget_config(max_heavy_renders: usize) -> ResourceBudgetConfig {
        ResourceBudgetConfig {
            max_heavy_renders,
            worker_threads_limit: 2,
            cpu_weight: 20,
            cpu_quota_percent: Some(150),
            memory_high_mb: 1024,
            memory_max_mb: 1536,
            tasks_max: 64,
            use_systemd_scope: false,
        }
    }

    #[tokio::test]
    async fn timeout_kills_entire_process_tree_with_zero_orphans() {
        let tmp = std::env::temp_dir().join(format!("p9x_rb_timeout_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).expect("mkdir");
        let pid_file = tmp.join("child.pid");

        let manager = ResourceBudgetManager::new(test_budget_config(1));
        let script = format!(
            "sleep 30 & echo $! > '{}' ; wait",
            pid_file.to_string_lossy()
        );
        let mut spec = IsolatedCommandSpec::new(
            "/bin/sh",
            vec!["-c".into(), script],
            WorkerStage::Render,
            "test_timeout_tree",
            Duration::from_millis(450),
        );
        spec.heavy_render = true;

        let res = run_isolated_command_with_manager(&manager, spec).await;
        assert!(res.is_err(), "expected timeout error");

        // Give the kernel a short moment to reap killed descendants.
        tokio::time::sleep(Duration::from_millis(120)).await;
        let child_pid: u32 = std::fs::read_to_string(&pid_file)
            .expect("child pid recorded")
            .trim()
            .parse()
            .expect("valid pid");
        assert!(
            !is_pid_alive(child_pid),
            "grandchild sleep process {child_pid} must not survive timeout"
        );

        let snap = manager.snapshot();
        assert_eq!(snap.queue.total_timeouts, 1);
        assert_eq!(snap.by_stage["render"].timeout_count, 1);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn cancelling_future_kills_entire_process_tree_with_zero_orphans() {
        let tmp = std::env::temp_dir().join(format!("p9x_rb_cancel_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).expect("mkdir");
        let pid_file = tmp.join("child.pid");

        let manager = ResourceBudgetManager::new(test_budget_config(1));
        let script = format!(
            "sleep 30 & echo $! > '{}' ; wait",
            pid_file.to_string_lossy()
        );
        let spec = IsolatedCommandSpec::new(
            "/bin/sh",
            vec!["-c".into(), script],
            WorkerStage::Transcription,
            "test_cancel_tree",
            Duration::from_secs(30),
        );

        let mgr_clone = manager.clone();
        let handle = tokio::spawn(async move {
            let _ = run_isolated_command_with_manager(&mgr_clone, spec).await;
        });

        // Wait until the grandchild PID file is written.
        let mut child_pid = None;
        for _ in 0..40 {
            if let Ok(content) = std::fs::read_to_string(&pid_file)
                && let Ok(pid) = content.trim().parse::<u32>()
            {
                child_pid = Some(pid);
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let child_pid = child_pid.expect("grandchild pid should be written before cancel");
        assert!(is_pid_alive(child_pid), "grandchild should be running");

        handle.abort();
        let _ = handle.await;
        tokio::time::sleep(Duration::from_millis(150)).await;

        assert!(
            !is_pid_alive(child_pid),
            "grandchild {child_pid} must be terminated when future is cancelled"
        );

        let snap = manager.snapshot();
        assert_eq!(snap.queue.total_cancellations, 1);
        assert_eq!(snap.by_stage["transcription"].cancelled_count, 1);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn heavy_render_semaphore_serializes_concurrent_renders() {
        let manager = ResourceBudgetManager::new(test_budget_config(1));
        let active = Arc::new(AtomicUsize::new(0));
        let max_seen = Arc::new(AtomicUsize::new(0));

        let mut tasks = Vec::new();
        for idx in 0..2 {
            let mgr = manager.clone();
            let act = active.clone();
            let max_s = max_seen.clone();
            tasks.push(tokio::spawn(async move {
                let _permit = mgr.acquire_heavy_render().await.expect("permit");
                let cur = act.fetch_add(1, Ordering::SeqCst) + 1;
                max_s.fetch_max(cur, Ordering::SeqCst);
                let mut spec = IsolatedCommandSpec::new(
                    "/bin/sh",
                    vec!["-c".into(), "sleep 0.25".into()],
                    WorkerStage::Render,
                    format!("render_{idx}"),
                    Duration::from_secs(5),
                );
                // Permit already held by test wrapper to observe overlap directly.
                spec.heavy_render = false;
                let res = run_isolated_command_with_manager(&mgr, spec)
                    .await
                    .expect("render ok");
                assert!(res.status.success());
                act.fetch_sub(1, Ordering::SeqCst);
            }));
        }

        for t in tasks {
            t.await.expect("join");
        }

        assert_eq!(max_seen.load(Ordering::SeqCst), 1);
        let snap = manager.snapshot();
        assert_eq!(snap.queue.max_observed_in_flight, 1);
        assert_eq!(snap.queue.in_flight, 0);
        assert_eq!(snap.by_stage["render"].ok_count, 2);
    }

    #[tokio::test]
    async fn stage_metrics_separate_render_transcription_llm_tts_and_capture_rss() {
        let manager = ResourceBudgetManager::new(test_budget_config(1));

        let mut render_spec = IsolatedCommandSpec::new(
            "/bin/sh",
            vec!["-c".into(), "sleep 0.15".into()],
            WorkerStage::Render,
            "stage_render",
            Duration::from_secs(5),
        );
        render_spec.capture_output = true;
        let r_res = run_isolated_command_with_manager(&manager, render_spec)
            .await
            .expect("render");
        assert!(r_res.status.success());
        assert!(r_res.peak_rss_kb.unwrap_or(0) > 0, "expected sampled RSS > 0");

        let stt_spec = IsolatedCommandSpec::new(
            "/bin/sh",
            vec!["-c".into(), "sleep 0.1".into()],
            WorkerStage::Transcription,
            "stage_stt",
            Duration::from_secs(5),
        );
        let _ = run_isolated_command_with_manager(&manager, stt_spec)
            .await
            .expect("stt");

        manager
            .measure_stage(WorkerStage::Llm, "stage_llm", async { Ok::<_, P9xError>(()) })
            .await
            .expect("llm");
        manager
            .measure_stage(WorkerStage::Tts, "stage_tts", async { Ok::<_, P9xError>(()) })
            .await
            .expect("tts");

        let snap = manager.snapshot();
        assert_eq!(snap.by_stage["render"].ok_count, 1);
        assert_eq!(snap.by_stage["transcription"].ok_count, 1);
        assert_eq!(snap.by_stage["llm"].ok_count, 1);
        assert_eq!(snap.by_stage["tts"].ok_count, 1);
        assert!(snap.by_stage["render"].max_peak_rss_kb.unwrap_or(0) > 0);
    }

    #[tokio::test]
    async fn phase0_corpus_captures_rss_pss_cpu_ttfo_temp_bytes_and_rtf() {
        let tmp = std::env::temp_dir().join(format!("p9x_rb_corpus_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).expect("mkdir");
        let artifact = tmp.join("artifact.bin");

        let manager = ResourceBudgetManager::new(test_budget_config(1));
        let py_script = format!(
            concat!(
                "import os, subprocess, sys, time\n",
                "buf = bytearray(8 * 1024 * 1024)\n",
                "for i in range(0, len(buf), 4096): buf[i] = 1\n",
                "child = subprocess.Popen(['/bin/sh', '-c', 'sleep 0.25'])\n",
                "with open({:?}, 'wb') as f: f.write(b'x' * 65536)\n",
                "time.sleep(0.06)\n",
                "print('FIRST_LINE', flush=True)\n",
                "s = sum(i * i for i in range(150000))\n",
                "time.sleep(0.08)\n",
                "child.wait()\n",
                "print(f'DONE {{s}}', flush=True)\n",
            ),
            artifact.to_string_lossy()
        );

        let mut spec = IsolatedCommandSpec::new(
            "/usr/bin/python3",
            vec!["-c".into(), py_script],
            WorkerStage::Encode,
            "corpus.python_worker",
            Duration::from_secs(15),
        )
        .with_temp_dir(&tmp)
        .with_media_duration_ms(2_000);
        spec.capture_output = true;

        let res = run_isolated_command_with_manager(&manager, spec)
            .await
            .expect("corpus worker ok");

        assert!(res.status.success());
        assert_eq!(res.runtime, WorkerRuntime::Python);
        assert!(
            res.peak_rss_kb.unwrap_or(0) > 4_096,
            "expected peak_rss_kb > 4 MiB, got {:?}",
            res.peak_rss_kb
        );
        #[cfg(target_os = "linux")]
        assert!(
            res.peak_pss_kb.unwrap_or(0) > 0,
            "expected peak_pss_kb > 0 on Linux, got {:?}",
            res.peak_pss_kb
        );
        assert!(res.cpu_user_ms.is_some(), "expected cpu_user_ms");
        assert!(res.cpu_sys_ms.is_some(), "expected cpu_sys_ms");
        let ttfo = res
            .time_to_first_output_ms
            .expect("expected time_to_first_output_ms");
        assert!(
            ttfo >= 40 && ttfo <= res.duration_ms,
            "unexpected ttfo={ttfo}ms vs duration={}ms",
            res.duration_ms
        );
        assert!(
            res.temp_bytes.unwrap_or(0) >= 65_536,
            "expected temp_bytes >= 65536, got {:?}",
            res.temp_bytes
        );
        assert!(res.rtf.unwrap_or(0.0) > 0.0, "expected rtf > 0");

        let snap = manager.snapshot();
        let sr = snap
            .by_stage_runtime
            .get("encode:python")
            .expect("encode:python aggregate present");
        assert_eq!(sr.stage, WorkerStage::Encode);
        assert_eq!(sr.runtime, WorkerRuntime::Python);
        assert_eq!(sr.stats.ok_count, 1);
        assert_eq!(sr.stats.total_external_wait_ms, 0);
        assert!(sr.stats.total_local_compute_ms > 0);
        assert!(sr.stats.max_peak_rss_kb.unwrap_or(0) > 4_096);
        assert_eq!(sr.stats.failure_reasons.get("completed"), Some(&1));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn phase0_percentiles_p50_p95_and_external_wait_separation() {
        let manager = ResourceBudgetManager::new(test_budget_config(1));

        // 20 deterministic local ffmpeg render durations: 10, 20, ..., 200 ms.
        for i in 1_u64..=20 {
            let duration_ms = i * 10;
            manager.record_metric(StageMetricRecord {
                timestamp: Utc::now().to_rfc3339(),
                stage: WorkerStage::Render,
                runtime: WorkerRuntime::Ffmpeg,
                job_name: format!("corpus.ffmpeg_{i}"),
                duration_ms,
                queue_wait_ms: i * 5,
                time_to_first_output_ms: Some(5),
                external_wait_ms: 0,
                cpu_user_ms: Some(20),
                cpu_sys_ms: Some(10),
                peak_rss_kb: Some(10_000 + i * 100),
                peak_pss_kb: Some(8_000 + i * 100),
                temp_bytes: Some(4096),
                media_duration_ms: Some(1000),
                rtf: None,
                exit_code: Some(0),
                outcome: StageOutcome::Ok,
                failure_reason: FailureReason::Completed,
                isolation_mode: IsolationMode::ProcessGroup,
                reason: None,
            });
        }

        // External LLM call (100% external wait, 0 local compute) + classified failure.
        manager
            .measure_external_stage(WorkerStage::Llm, "corpus.llm_ok", async {
                tokio::time::sleep(Duration::from_millis(30)).await;
                Ok::<_, P9xError>(())
            })
            .await
            .expect("llm ok");

        let err_res: P9xResult<()> = manager
            .measure_external_stage(WorkerStage::Llm, "corpus.llm_err", async {
                tokio::time::sleep(Duration::from_millis(15)).await;
                Err(P9xError::ServiceUnavailable("HTTP 503 upstream".into()))
            })
            .await;
        assert!(err_res.is_err());

        let snap = manager.snapshot();
        let render_ff = &snap.by_stage_runtime["render:ffmpeg"].stats;
        assert_eq!(render_ff.count, 20);
        assert_eq!(render_ff.p50_duration_ms, 100);
        assert_eq!(render_ff.p95_duration_ms, 190);
        assert_eq!(render_ff.p50_queue_wait_ms, 50);
        assert_eq!(render_ff.p95_queue_wait_ms, 95);
        assert_eq!(render_ff.total_external_wait_ms, 0);
        assert_eq!(render_ff.total_local_compute_ms, 2100);
        assert_eq!(render_ff.total_cpu_ms, 600);
        assert_eq!(render_ff.total_temp_bytes, 20 * 4096);
        assert_eq!(render_ff.p50_peak_rss_kb, Some(11_000));
        assert_eq!(render_ff.p95_peak_rss_kb, Some(11_900));
        assert!(render_ff.avg_rtf.unwrap_or(0.0) > 0.1);

        let llm_ext = &snap.by_stage_runtime["llm:external_http"].stats;
        assert_eq!(llm_ext.ok_count, 1);
        assert_eq!(llm_ext.failed_count, 1);
        assert_eq!(llm_ext.total_local_compute_ms, 0);
        assert!(llm_ext.total_external_wait_ms >= 40);
        assert_eq!(llm_ext.failure_reasons.get("completed"), Some(&1));
        assert_eq!(llm_ext.failure_reasons.get("external_error"), Some(&1));
    }

    #[test]
    fn phase0_backward_compatible_deserialization() {
        let legacy_record = serde_json::json!({
            "timestamp": "2026-12-16T00:00:00Z",
            "stage": "render",
            "job_name": "legacy.job",
            "duration_ms": 120,
            "queue_wait_ms": 5,
            "peak_rss_kb": 4096,
            "exit_code": 0,
            "outcome": "ok",
            "isolation_mode": "process_group"
        });
        let parsed: StageMetricRecord =
            serde_json::from_value(legacy_record).expect("legacy StageMetricRecord deserializes");
        assert_eq!(parsed.runtime, WorkerRuntime::Rust);
        assert_eq!(parsed.external_wait_ms, 0);
        assert_eq!(parsed.failure_reason, FailureReason::Completed);
        assert!(parsed.peak_pss_kb.is_none());
    }
}
