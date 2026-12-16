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
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::process::Command;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

const MAX_RECENT_METRICS: usize = 200;

/// Logical pipeline stage for resource telemetry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkerStage {
    Render,
    Transcription,
    Llm,
    Tts,
}

impl WorkerStage {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Render => "render",
            Self::Transcription => "transcription",
            Self::Llm => "llm",
            Self::Tts => "tts",
        }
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
    pub job_name: String,
    pub duration_ms: u64,
    pub queue_wait_ms: u64,
    pub peak_rss_kb: Option<u64>,
    pub exit_code: Option<i32>,
    pub outcome: StageOutcome,
    pub isolation_mode: IsolationMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Aggregated statistics for a single stage.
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
    pub max_peak_rss_kb: Option<u64>,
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
    aggregates: Mutex<HashMap<WorkerStage, StageAggregate>>,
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
        if record.outcome == StageOutcome::Timeout {
            self.inner.total_timeouts.fetch_add(1, Ordering::SeqCst);
        } else if record.outcome == StageOutcome::Cancelled {
            self.inner.total_cancellations.fetch_add(1, Ordering::SeqCst);
        }

        tracing::info!(
            target: "p9x.resource_budget",
            stage = record.stage.as_str(),
            job = %record.job_name,
            duration_ms = record.duration_ms,
            queue_wait_ms = record.queue_wait_ms,
            peak_rss_kb = ?record.peak_rss_kb,
            exit_code = ?record.exit_code,
            outcome = ?record.outcome,
            isolation = ?record.isolation_mode,
            "stage execution recorded"
        );

        {
            let mut agg_map = self.inner.aggregates.lock().unwrap();
            let agg = agg_map.entry(record.stage).or_default();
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
            if let Some(rss) = record.peak_rss_kb {
                agg.max_peak_rss_kb = Some(agg.max_peak_rss_kb.map_or(rss, |cur| cur.max(rss)));
            }
        }

        let mut recent = self.inner.metrics.lock().unwrap();
        if recent.len() >= MAX_RECENT_METRICS {
            recent.pop_front();
        }
        recent.push_back(record);
    }

    /// Measure an async in-process stage (such as `llm` or `tts` HTTP requests).
    pub async fn measure_stage<T, F>(
        &self,
        stage: WorkerStage,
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
        let (outcome, reason) = match &res {
            Ok(_) => (StageOutcome::Ok, None),
            Err(e) => {
                let msg = e.to_string();
                let lowered = msg.to_lowercase();
                if lowered.contains("timeout") || lowered.contains("timed out") {
                    (StageOutcome::Timeout, Some("timeout".into()))
                } else {
                    (StageOutcome::Failed, Some("error".into()))
                }
            }
        };
        self.record_metric(StageMetricRecord {
            timestamp: Utc::now().to_rfc3339(),
            stage,
            job_name,
            duration_ms,
            queue_wait_ms: 0,
            peak_rss_kb: read_self_rss_kb(),
            exit_code: None,
            outcome,
            isolation_mode: IsolationMode::InProcess,
            reason,
        });
        res
    }

    /// Export a thread-safe JSON snapshot of queue state and per-stage aggregates.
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
            for (stage, stats) in agg.iter() {
                by_stage.insert(stage.as_str().to_string(), stats.clone());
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

/// RAII guard that kills the entire process group (and optional systemd scope) on drop
/// unless explicitly disarmed after clean completion.
pub struct ProcessTreeGuard {
    pgid: Option<u32>,
    scope_unit: Option<String>,
    disarmed: bool,
    on_cancel: Option<(ResourceBudgetManager, WorkerStage, String, Instant, u64, IsolationMode)>,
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
        self.on_cancel = Some((manager, stage, job_name, started, queue_wait_ms, isolation_mode));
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
            if let Some((manager, stage, job_name, started, queue_wait_ms, isolation_mode)) =
                self.on_cancel.take()
            {
                manager.record_metric(StageMetricRecord {
                    timestamp: Utc::now().to_rfc3339(),
                    stage,
                    job_name,
                    duration_ms: started.elapsed().as_millis() as u64,
                    queue_wait_ms,
                    peak_rss_kb: None,
                    exit_code: None,
                    outcome: StageOutcome::Cancelled,
                    isolation_mode,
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
    pub job_name: String,
    pub timeout: Duration,
    /// When true, serializes execution through the heavy-render semaphore (default 1).
    pub heavy_render: bool,
    /// When true, lowers CPU/IO scheduling priority (`systemd-run` / `nice` + `ionice`).
    pub low_priority: bool,
    /// Capture stdout/stderr (otherwise redirected to `/dev/null`).
    pub capture_output: bool,
}

impl IsolatedCommandSpec {
    pub fn new(
        program: impl Into<PathBuf>,
        args: Vec<String>,
        stage: WorkerStage,
        job_name: impl Into<String>,
        timeout: Duration,
    ) -> Self {
        Self {
            program: program.into(),
            args,
            current_dir: None,
            env: Vec::new(),
            stage,
            job_name: job_name.into(),
            timeout,
            heavy_render: matches!(stage, WorkerStage::Render),
            low_priority: true,
            capture_output: false,
        }
    }
}

/// Output and telemetry from an isolated subprocess execution.
#[derive(Debug, Clone)]
pub struct IsolatedCommandResult {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub duration_ms: u64,
    pub queue_wait_ms: u64,
    pub peak_rss_kb: Option<u64>,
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
/// cleanup on timeout or cancellation, plus per-stage duration and peak RSS telemetry.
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
        manager.record_metric(StageMetricRecord {
            timestamp: Utc::now().to_rfc3339(),
            stage: spec.stage,
            job_name: spec.job_name.clone(),
            duration_ms: started.elapsed().as_millis() as u64,
            queue_wait_ms,
            peak_rss_kb: None,
            exit_code: None,
            outcome: StageOutcome::Failed,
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
    let mut tree_guard = ProcessTreeGuard::new(child_pid, scope_unit.clone()).with_cancel_metric(
        manager.clone(),
        spec.stage,
        spec.job_name.clone(),
        started,
        queue_wait_ms,
        isolation_mode,
    );

    // Lightweight RSS sampler for the process group (Linux `/proc`).
    let peak_rss = Arc::new(AtomicU64::new(0));
    let rss_sampler = child_pid.map(|pgid| {
        let peak_clone = peak_rss.clone();
        tokio::spawn(async move {
            loop {
                if let Some(rss_kb) = sample_pgroup_rss_kb(pgid) {
                    let mut prev = peak_clone.load(Ordering::Relaxed);
                    while rss_kb > prev {
                        match peak_clone.compare_exchange(
                            prev,
                            rss_kb,
                            Ordering::Relaxed,
                            Ordering::Relaxed,
                        ) {
                            Ok(_) => break,
                            Err(actual) => prev = actual,
                        }
                    }
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
    });

    // Spawn stdout/stderr readers concurrently when capturing output so pipes never deadlock
    // and we still retain `&mut child` for explicit kill + wait on timeout.
    let stdout_task = child.stdout.take().map(|mut out| {
        tokio::spawn(async move {
            let mut buf = Vec::new();
            let _ = tokio::io::AsyncReadExt::read_to_end(&mut out, &mut buf).await;
            buf
        })
    });
    let stderr_task = child.stderr.take().map(|mut err| {
        tokio::spawn(async move {
            let mut buf = Vec::new();
            let _ = tokio::io::AsyncReadExt::read_to_end(&mut err, &mut buf).await;
            buf
        })
    });

    let wait_res = tokio::time::timeout(spec.timeout, child.wait()).await;

    if let Some(handle) = rss_sampler {
        handle.abort();
    }

    let sampled_rss = {
        let val = peak_rss.load(Ordering::Relaxed);
        if val > 0 { Some(val) } else { None }
    };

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

            let duration_ms = started.elapsed().as_millis() as u64;
            let outcome = if status.success() {
                StageOutcome::Ok
            } else {
                StageOutcome::Failed
            };
            manager.record_metric(StageMetricRecord {
                timestamp: Utc::now().to_rfc3339(),
                stage: spec.stage,
                job_name: spec.job_name,
                duration_ms,
                queue_wait_ms,
                peak_rss_kb: sampled_rss,
                exit_code: status.code(),
                outcome,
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
                duration_ms,
                queue_wait_ms,
                peak_rss_kb: sampled_rss,
                isolation_mode,
            })
        }
        Ok(Err(e)) => {
            tree_guard.terminate_now();
            let _ = child.wait().await;
            let duration_ms = started.elapsed().as_millis() as u64;
            manager.record_metric(StageMetricRecord {
                timestamp: Utc::now().to_rfc3339(),
                stage: spec.stage,
                job_name: spec.job_name.clone(),
                duration_ms,
                queue_wait_ms,
                peak_rss_kb: sampled_rss,
                exit_code: None,
                outcome: StageOutcome::Failed,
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
            let duration_ms = started.elapsed().as_millis() as u64;
            manager.record_metric(StageMetricRecord {
                timestamp: Utc::now().to_rfc3339(),
                stage: spec.stage,
                job_name: spec.job_name.clone(),
                duration_ms,
                queue_wait_ms,
                peak_rss_kb: sampled_rss,
                exit_code: None,
                outcome: StageOutcome::Timeout,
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

/// Sample total RSS (in KiB) of all Linux processes belonging to process group `pgid`.
pub fn sample_pgroup_rss_kb(pgid: u32) -> Option<u64> {
    #[cfg(not(target_os = "linux"))]
    {
        let _ = pgid;
        None
    }
    #[cfg(target_os = "linux")]
    {
        let mut total_kb: u64 = 0;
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
            let stat_path = entry.path().join("stat");
            let Ok(stat) = std::fs::read_to_string(&stat_path) else {
                continue;
            };
            // Fields after the last `)`: state(0), ppid(1), pgrp(2), ...
            let Some(rparen) = stat.rfind(')') else {
                continue;
            };
            let rest = stat.get(rparen + 2..)?;
            let mut fields = rest.split_whitespace();
            let _state = fields.next()?;
            let _ppid = fields.next()?;
            let pgrp = fields.next().and_then(|s| s.parse::<u32>().ok());
            if pgrp != Some(pgid) {
                continue;
            }
            found = true;
            let status_path = entry.path().join("status");
            if let Ok(status_text) = std::fs::read_to_string(&status_path)
                && let Some(kb) = parse_vm_rss_kb(&status_text)
            {
                total_kb = total_kb.saturating_add(kb);
            }
        }
        if found { Some(total_kb) } else { None }
    }
}

fn read_self_rss_kb() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let text = std::fs::read_to_string("/proc/self/status").ok()?;
        parse_vm_rss_kb(&text)
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

fn parse_vm_rss_kb(status_text: &str) -> Option<u64> {
    for line in status_text.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            return rest.split_whitespace().next().and_then(|v| v.parse().ok());
        }
    }
    None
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
}
