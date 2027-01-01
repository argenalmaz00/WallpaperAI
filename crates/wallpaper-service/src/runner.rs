//! Job runner: owns the inference worker child process and executes queued
//! generation jobs one at a time, reporting progress into the shared state.

use crate::state::{
    cpu_required_ram_mb, evaluate_gpu_memory, gpu_required_host_ram_mb,
    gpu_resident_weight_budget_mb, new_id, short_id, AppState, RAM_MARGIN_MB,
};
use serde_json::json;
use std::io::BufRead as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{mpsc, oneshot};
use wallpaper_core::*;
use wallpaper_inference::worker::{WorkerEvent, WorkerRequest};
use wallpaper_scheduler as sched;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// How long the service waits for the worker to confirm a model unload in the
/// idle runner loop before terminating the worker to free the memory.
const UNLOAD_ACK_TIMEOUT: Duration = Duration::from_secs(5);
/// Shorter unload wait while a running job is being interrupted (window close):
/// cancel first, then release the model or kill the worker.
const UNLOAD_ACK_TIMEOUT_ACTIVE: Duration = Duration::from_secs(3);
/// How long an active job gets to stop after Cancel before the worker is
/// asked to unload / is terminated.
const CANCEL_STOP_TIMEOUT: Duration = Duration::from_secs(3);
/// Watchdog: maximum time to wait for the first worker event after sending
/// `Generate` (the worker emits `Loading` before creating the engine; with a
/// cached model the first event is a `Progress` event from the first step).
const JOB_START_TIMEOUT: Duration = Duration::from_secs(120);
/// Watchdog: maximum time for loading the model (from the loading phase start
/// until real sampling begins). The engine emits only `loading`/`executing`/
/// `preparing` progress while loading and initializing weights, and large
/// models on the CPU engine can take many minutes.
const JOB_LOAD_TIMEOUT: Duration = Duration::from_secs(900);
/// Watchdog: maximum time without real sampling/decode progress on a GPU
/// backend. A stalled sample/decode means the engine is stuck.
const JOB_SAMPLE_STALL_TIMEOUT: Duration = Duration::from_secs(180);
/// Watchdog: maximum time without real sampling/decode progress on the CPU
/// backend. A single CPU diffusion step at 1920x1080 can take well over a
/// minute, so GPU-sized stalls are false positives on CPU.
const JOB_SAMPLE_STALL_TIMEOUT_CPU: Duration = Duration::from_secs(600);
/// After a cancel request is forwarded to the worker, how long it gets to
/// report `Done`/`Error` before the worker is killed. Short because the user
/// asked to stop; long enough for the engine's cooperative cancellation check.
const CANCEL_GRACE_TIMEOUT: Duration = Duration::from_secs(4);

/// Outcome of one [`run_job`] invocation, consumed by the runner loop.
enum JobOutcome {
    /// The job finished (completed, failed, interrupted or cancelled); continue
    /// with the next queued job.
    Continue,
    /// The service must stop (shutdown requested).
    Stop,
    /// The GPU attempt failed (out-of-memory / worker crash / watchdog
    /// timeout) and the worker is dead or unusable: respawn the worker and run
    /// the returned job once on the CPU backend. The job keeps its original
    /// params; the runner forces the CPU backend for this one retry only.
    RetryCpu(Box<Job>),
}

/// Watchdog phase of a running generation job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WatchPhase {
    /// `Generate` was sent; waiting for the first worker event.
    Starting,
    /// The engine is loading/preparing the model (weights, graph execution
    /// setup, offload/upload). These stages never count as sampling.
    Loading,
    /// Real sampling progress or post-sampling decode work has been observed.
    Sampling,
}

impl WatchPhase {
    fn timeout(self, on_cpu: bool) -> Duration {
        match self {
            WatchPhase::Starting => JOB_START_TIMEOUT,
            WatchPhase::Loading => JOB_LOAD_TIMEOUT,
            WatchPhase::Sampling => {
                if on_cpu {
                    JOB_SAMPLE_STALL_TIMEOUT_CPU
                } else {
                    JOB_SAMPLE_STALL_TIMEOUT
                }
            }
        }
    }

    fn message_timeout(self, backend_key: &str) -> Duration {
        self.timeout(backend_key.eq_ignore_ascii_case("cpu"))
    }

    /// Human-readable timeout reason used in job errors and logs.
    fn timed_out_message(self, backend_key: &str) -> String {
        let secs = self.message_timeout(backend_key).as_secs();
        match self {
            WatchPhase::Starting => format!(
                "Generation on the {backend_key} backend timed out after {secs}s: the inference worker did not respond after the request was sent and was stopped to free memory"
            ),
            WatchPhase::Loading => format!(
                "Generation on the {backend_key} backend stalled during model loading (no sampling progress for {secs}s) and was stopped to free memory"
            ),
            WatchPhase::Sampling => format!(
                "Generation on the {backend_key} backend stalled during sampling (no progress event for {secs}s) and was stopped to free memory"
            ),
        }
    }
}

/// How a `Progress` stage emitted by the engine relates to the watchdog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StageClass {
    /// Pre-sampling model work: tensor loading (`loading`, including a final
    /// `loading 100%`), graph execution start (`executing`) and weight
    /// preparation/upload (`preparing`). These can be slow on CPU and must
    /// never move the watchdog into the sampling phase.
    Loading,
    /// Denoising steps (`sampling`).
    Sampling,
    /// Post-sampling work (`tiling`, VAE encode/decode, ...). Proves the model
    /// finished loading and sampling/decode is progressing.
    Decode,
    /// Unrecognized stage: never changes the watchdog phase or deadline.
    Other,
}

fn classify_progress_stage(stage: &str) -> StageClass {
    match stage.trim().to_ascii_lowercase().as_str() {
        "loading" | "executing" | "preparing" => StageClass::Loading,
        "sampling" => StageClass::Sampling,
        "tiling" | "vae_encode" | "vae_decode" | "audio_decode" | "video_upscale" => {
            StageClass::Decode
        }
        _ => StageClass::Other,
    }
}

/// Stage id shown to the UI for a `Progress` event. The watchdog keeps its
/// coarse phase classification (`sampling` for all post-sampling work), but
/// the overlay/activity queue show the actual pipeline stage (`tiling`,
/// `vae_decode`, `preparing`, ...). Load-time/unknown events never regress an
/// active sampling phase back to a loading label.
fn display_progress_stage(reported: &str, watchdog_stage: &str) -> String {
    let raw = reported.trim().to_ascii_lowercase();
    if raw.is_empty() {
        return watchdog_stage.to_string();
    }
    match raw.as_str() {
        // Concrete pipeline stages reported by the engine/worker are shown
        // verbatim even when the watchdog keeps its coarse "sampling" phase.
        "sampling" | "tiling" | "vae_encode" | "decode" | "vae_decode" | "audio_decode"
        | "video_upscale" | "compiling" | "saving" | "preparing" | "executing" => raw,
        // A late "loading" tick must not regress an active sampling phase back
        // to a load label; unknown stages fall back to the watchdog's stage.
        _ => watchdog_stage.to_string(),
    }
}

/// Watchdog state for one job attempt. All transitions take `now` explicitly
/// so phase changes, deadline renewal and cancel grace are unit-testable.
struct Watchdog {
    phase: WatchPhase,
    on_cpu: bool,
    /// Deadline of the current watchdog phase. Never advanced by loading or
    /// unrelated events; only real sampling/decode (or a phase start) renews it.
    deadline: Instant,
    /// Set once a cancel request was forwarded; while set it is the only
    /// deadline that can fire.
    cancel_deadline: Option<Instant>,
}

impl Watchdog {
    fn new(backend_key: &str, now: Instant) -> Self {
        let on_cpu = backend_key.eq_ignore_ascii_case("cpu");
        let phase = WatchPhase::Starting;
        Self {
            phase,
            on_cpu,
            deadline: now + phase.timeout(on_cpu),
            cancel_deadline: None,
        }
    }

    /// Worker reported the start of a model load. Gives the load its full
    /// timeout; repeated/loading progress events do not reset it.
    fn on_loading(&mut self, now: Instant) {
        if self.phase == WatchPhase::Starting {
            self.phase = WatchPhase::Loading;
            self.deadline = now + WatchPhase::Loading.timeout(self.on_cpu);
        }
    }

    /// Process a `Progress` event for this job and return the UI stage to show.
    fn on_progress(&mut self, stage: &str, now: Instant) -> &'static str {
        match classify_progress_stage(stage) {
            StageClass::Loading => {
                match self.phase {
                    WatchPhase::Starting => {
                        // No worker `Loading` event (for example a cached
                        // engine whose residual weights load inside
                        // generate()): start the loading phase with its full
                        // timeout once.
                        self.phase = WatchPhase::Loading;
                        self.deadline = now + WatchPhase::Loading.timeout(self.on_cpu);
                    }
                    WatchPhase::Loading => {
                        // Loading progress is activity for the UI but never
                        // extends the loading deadline (otherwise steady
                        // loading ticks would hide a hung load forever).
                    }
                    WatchPhase::Sampling => {
                        // Never regress an active sampling phase or renew its
                        // deadline on a loading event.
                    }
                }
                if self.phase == WatchPhase::Sampling {
                    "sampling"
                } else {
                    "loading"
                }
            }
            StageClass::Sampling => {
                self.phase = WatchPhase::Sampling;
                self.deadline = now + WatchPhase::Sampling.timeout(self.on_cpu);
                "sampling"
            }
            StageClass::Decode => {
                self.phase = WatchPhase::Sampling;
                self.deadline = now + WatchPhase::Sampling.timeout(self.on_cpu);
                "sampling"
            }
            StageClass::Other => {
                if self.phase == WatchPhase::Sampling {
                    "sampling"
                } else {
                    "loading"
                }
            }
        }
    }

    /// Record a cancel request. Returns true only for the first request;
    /// repeated cancels are idempotent and never extend the grace period.
    fn request_cancel(&mut self, now: Instant) -> bool {
        if self.cancel_deadline.is_some() {
            return false;
        }
        self.cancel_deadline = Some(now + CANCEL_GRACE_TIMEOUT);
        true
    }

    fn cancel_pending(&self) -> bool {
        self.cancel_deadline.is_some()
    }

    /// The next instant the event loop must wake up for.
    fn next_deadline(&self) -> Instant {
        self.cancel_deadline.unwrap_or(self.deadline)
    }

    /// Shift the current phase deadline (and a pending cancel grace deadline,
    /// if any) forward by `by`, excluding time during which the worker process
    /// was suspended from the watchdog timeouts.
    pub fn shift_deadlines(&mut self, by: Duration) {
        self.deadline += by;
        if let Some(cancel_deadline) = self.cancel_deadline.as_mut() {
            *cancel_deadline += by;
        }
    }

    fn cancel_expired(&self, now: Instant) -> bool {
        self.cancel_deadline
            .map(|d| now >= d)
            .unwrap_or(false)
    }

    /// True when the current non-cancel phase deadline has passed. While a
    /// cancel is pending the cancel grace deadline is authoritative instead.
    fn phase_expired(&self, now: Instant) -> bool {
        self.cancel_deadline.is_none() && now >= self.deadline
    }
}

/// Backend request used to resolve one attempt: an explicit attempt-local
/// override (the single CPU retry) wins over the job's stored selection.
fn effective_backend_request<'a>(
    params: &'a GenerationParams,
    forced_backend: Option<&'a str>,
) -> Option<&'a str> {
    forced_backend.or(params.backend.as_deref())
}

/// Whether a failed attempt may still be retried once on the CPU backend.
fn can_retry_on_cpu(backend_key: &str, cpu_retry_available: bool) -> bool {
    backend_key != "cpu" && cpu_retry_available
}

pub enum JobCommand {
    Run,
    Cancel { job_id: String },
    /// Temporarily suspend the worker process of a running background job via
    /// the OS so in-memory generation progress is preserved. `reasons` are the
    /// concrete non-resource waiting conditions that triggered the pause.
    Pause { job_id: String, reasons: Vec<String> },
    /// Resume a previously paused background job's worker process.
    Resume { job_id: String },
    /// Cancel a running background job automatically (for example on critical
    /// RAM shortage), preserving the reason in the job error/status.
    PreemptCancel { job_id: String, reason: String },
    RestartWorker,
    /// Drop the cached inference model from memory now; an active generation
    /// is cancelled first. Sent when the GUI window closes or hides.
    ReleaseMemory,
    Shutdown,
    Probe {
        model_id: String,
        model_path: String,
        respond: oneshot::Sender<Result<String, String>>,
    },
}

/// `PROCESS_SUSPEND_RESUME` access right for `OpenProcess`.
#[cfg(windows)]
const PROCESS_SUSPEND_RESUME: u32 = 0x0800;

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn OpenProcess(desired_access: u32, inherit_handle: i32, process_id: u32) -> isize;
    fn CloseHandle(object: isize) -> i32;
}

#[cfg(windows)]
#[link(name = "ntdll")]
extern "system" {
    fn NtSuspendProcess(process_handle: isize) -> i32;
    fn NtResumeProcess(process_handle: isize) -> i32;
}

/// Suspend a running process (all of its threads) at the OS level so its
/// in-memory state is preserved while it consumes no CPU/GPU time.
#[cfg(windows)]
pub fn suspend_process(pid: u32) -> Result<(), String> {
    if pid == 0 {
        return Err("Cannot suspend inference worker: invalid pid 0".into());
    }
    unsafe {
        let handle = OpenProcess(PROCESS_SUSPEND_RESUME, 0, pid);
        if handle == 0 {
            return Err(format!(
                "OpenProcess(PROCESS_SUSPEND_RESUME) failed for inference worker pid {pid}: {}",
                std::io::Error::last_os_error()
            ));
        }
        let status = NtSuspendProcess(handle);
        CloseHandle(handle);
        if status < 0 {
            return Err(format!(
                "NtSuspendProcess failed for inference worker pid {pid}: NTSTATUS 0x{:08X} ({status})",
                status as u32
            ));
        }
        Ok(())
    }
}

#[cfg(not(windows))]
pub fn suspend_process(pid: u32) -> Result<(), String> {
    Err(format!(
        "Suspending inference worker pid {pid} is not supported on this platform"
    ))
}

/// Resume a process previously suspended with [`suspend_process`].
#[cfg(windows)]
pub fn resume_process(pid: u32) -> Result<(), String> {
    if pid == 0 {
        return Err("Cannot resume inference worker: invalid pid 0".into());
    }
    unsafe {
        let handle = OpenProcess(PROCESS_SUSPEND_RESUME, 0, pid);
        if handle == 0 {
            return Err(format!(
                "OpenProcess(PROCESS_SUSPEND_RESUME) failed for inference worker pid {pid}: {}",
                std::io::Error::last_os_error()
            ));
        }
        let status = NtResumeProcess(handle);
        CloseHandle(handle);
        if status < 0 {
            return Err(format!(
                "NtResumeProcess failed for inference worker pid {pid}: NTSTATUS 0x{:08X} ({status})",
                status as u32
            ));
        }
        Ok(())
    }
}

#[cfg(not(windows))]
pub fn resume_process(pid: u32) -> Result<(), String> {
    Err(format!(
        "Resuming inference worker pid {pid} is not supported on this platform"
    ))
}

enum WorkerChild {
    /// Normal child started with `tokio::process::Command` (console mode, or
    /// when no separate interactive session exists).
    Tokio(Child),
    /// Worker started in the logged-in user session from a session-0 service.
    Session(crate::winsession::SessionChild),
}

impl WorkerChild {
    async fn kill(&mut self) {
        match self {
            WorkerChild::Tokio(child) => {
                let _ = child.start_kill();
                let _ = tokio::time::timeout(Duration::from_secs(3), child.wait()).await;
            }
            WorkerChild::Session(child) => child.kill(),
        }
    }

    async fn exited(&mut self) -> bool {
        match self {
            WorkerChild::Tokio(child) => match child.try_wait() {
                Ok(Some(_)) => true,
                Ok(None) => false,
                Err(_) => true,
            },
            WorkerChild::Session(child) => child.has_exited(),
        }
    }
}

enum WorkerStdin {
    Tokio(ChildStdin),
    Session(tokio::fs::File),
}

struct WorkerProc {
    child: WorkerChild,
    stdin: WorkerStdin,
    events: mpsc::UnboundedReceiver<WorkerEvent>,
    pid: u32,
    /// Session the worker process runs in. `Some` only for workers started
    /// in an interactive user session via `CreateProcessAsUserW`; `None` for
    /// ordinary child processes (console mode or service session 0).
    session: Option<u32>,
    alive: bool,
}

/// Whether an existing inference worker must be restarted because the
/// interactive session it was launched in is gone (or because it still runs
/// in the service session while a user session is available).
///
/// Console-mode services (`service_session != 0`) manage the worker as an
/// ordinary child and never restart it for session reasons.
fn worker_needs_restart(
    worker_session: Option<u32>,
    live_sessions: &[u32],
    service_session: u32,
) -> bool {
    if service_session != 0 {
        return false;
    }
    match worker_session {
        Some(ws) => !live_sessions.contains(&ws),
        None => !live_sessions.is_empty(),
    }
}

fn dispatch_worker_line(line: &str, tx: &mpsc::UnboundedSender<WorkerEvent>) {
    let t = line.trim();
    if t.is_empty() {
        return;
    }
    match serde_json::from_str::<WorkerEvent>(t) {
        Ok(ev) => {
            let _ = tx.send(ev);
        }
        Err(_) => {
            let preview: String = t.chars().take(200).collect();
            tracing::debug!("worker stdout: {preview}");
        }
    }
}

impl WorkerProc {
    async fn spawn(state: &Arc<AppState>) -> Result<Self, String> {
        // Installed layout: worker lives next to the service binaries (app_home).
        // Development layout: the service binary sits in target\<profile>, so
        // also look next to the running executable.
        let candidates = [
            state.app_home.join("WallpaperAIInferenceWorker.exe"),
            paths::exe_dir().join("WallpaperAIInferenceWorker.exe"),
        ];
        let Some(exe) = candidates.into_iter().find(|p| p.is_file()) else {
            let exe = state.app_home.join("WallpaperAIInferenceWorker.exe");
            return Err(format!(
                "Inference worker executable not found: {}",
                exe.display()
            ));
        };
        // A Windows service runs in session 0. GPU drivers on this machine
        // (Hyper-V GPU-PV) only expose the GPU to the interactive user
        // session, so launch the worker with the token of an active signed-in
        // user session (preferring the session reported as interactive in
        // the presence snapshot, otherwise the console session with a user,
        // otherwise any active RDP session). Ordinary child processes are
        // only used from a user session or when nobody is signed in.
        let preferred = if crate::winsession::current_session_id() == 0 {
            state.presence().session_id
        } else {
            None
        };
        let cross_session = crate::winsession::current_session_id() == 0
            && !crate::winsession::user_sessions_for_service(preferred).is_empty();
        let (mut me, launched_in) = if cross_session {
            let mut proc = crate::winsession::spawn_in_user_session(
                &exe,
                &[std::ffi::OsString::from("--stdio")],
                preferred,
            )
            .map_err(|e| format!("spawn worker in interactive user session: {e}"))?;
            let stdin_file = proc.stdin.take().ok_or_else(|| "worker stdin unavailable".to_string())?;
            let stdout_file = proc.stdout.take().ok_or_else(|| "worker stdout unavailable".to_string())?;
            let pid = proc.child.pid;
            let session = proc.child.session;
            let (tx, rx) = mpsc::unbounded_channel();
            std::thread::spawn(move || {
                let reader = std::io::BufReader::new(stdout_file);
                for line in reader.lines() {
                    match line {
                        Ok(l) => dispatch_worker_line(&l, &tx),
                        Err(_) => break,
                    }
                }
            });
            tracing::info!(
                "Inference worker process started in interactive user session {session} (pid {pid})"
            );
            let me = Self {
                child: WorkerChild::Session(proc.child),
                stdin: WorkerStdin::Session(tokio::fs::File::from_std(stdin_file)),
                events: rx,
                pid,
                session: Some(session),
                alive: true,
            };
            (me, format!("session {session}"))
        } else {
            let mut cmd = Command::new(&exe);
            cmd.arg("--stdio")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                // Drain worker logs (and engine stderr) instead of discarding
                // them: the pipe is read continuously so the worker can never
                // block on a full stderr buffer, and lines land in the
                // service log at debug level.
                .stderr(Stdio::piped())
                .creation_flags(CREATE_NO_WINDOW)
                .kill_on_drop(true);
            cmd.env("WALLPAPER_AI_LOG", "info");
            let mut child = cmd.spawn().map_err(|e| format!("spawn worker: {e}"))?;
            let stdin = child.stdin.take().ok_or_else(|| "worker stdin unavailable".to_string())?;
            let stdout = child.stdout.take().ok_or_else(|| "worker stdout unavailable".to_string())?;
            let stderr = child.stderr.take();
            let pid = child.id().unwrap_or(0);
            let (tx, rx) = mpsc::unbounded_channel();
            tokio::spawn(async move {
                let mut lines = BufReader::new(stdout).lines();
                loop {
                    match lines.next_line().await {
                        Ok(Some(line)) => dispatch_worker_line(&line, &tx),
                        _ => break,
                    }
                }
            });
            if let Some(stderr) = stderr {
                tokio::spawn(async move {
                    let mut lines = BufReader::new(stderr).lines();
                    while let Ok(Some(line)) = lines.next_line().await {
                        let trimmed = line.trim();
                        if !trimmed.is_empty() {
                            let preview: String = trimmed.chars().take(400).collect();
                            tracing::debug!(target: "inference_worker", "{preview}");
                        }
                    }
                });
            }
            let me = Self {
                child: WorkerChild::Tokio(child),
                stdin: WorkerStdin::Tokio(stdin),
                events: rx,
                pid,
                session: None,
                alive: true,
            };
            (me, "service session".to_string())
        };
        match tokio::time::timeout(Duration::from_secs(20), me.events.recv()).await {
            Ok(Some(WorkerEvent::Ready { version, .. })) => {
                tracing::info!("Inference worker started (pid {}, version {version}, {launched_in})", me.pid);
                Ok(me)
            }
            Ok(Some(_)) => Ok(me),
            Ok(None) => Err("inference worker exited during startup".into()),
            Err(_) => Err("inference worker did not become ready within 20 seconds".into()),
        }
    }

    async fn send(&mut self, value: &serde_json::Value) -> Result<(), String> {
        let mut line = serde_json::to_string(value).map_err(|e| e.to_string())?;
        line.push('\n');
        let written = match &mut self.stdin {
            WorkerStdin::Tokio(stdin) => match stdin.write_all(line.as_bytes()).await {
                Ok(()) => stdin.flush().await,
                Err(e) => Err(e),
            },
            WorkerStdin::Session(file) => match file.write_all(line.as_bytes()).await {
                Ok(()) => file.flush().await,
                Err(e) => Err(e),
            },
        };
        match written {
            Ok(()) => Ok(()),
            Err(e) => {
                self.alive = false;
                Err(format!("worker stdin write failed: {e}"))
            }
        }
    }

    async fn kill(&mut self) {
        self.child.kill().await;
        self.alive = false;
    }

    async fn exited(&mut self) -> bool {
        self.child.exited().await
    }
}

fn set_worker_status(state: &Arc<AppState>, f: impl FnOnce(&mut WorkerStatus)) {
    let mut inner = state.inner.lock().unwrap();
    f(&mut inner.worker);
}

/// Ask the worker to drop its cached engine and wait for the acknowledgement.
/// Returns `true` only when the worker confirmed that no model is loaded.
/// Other queued events (for example leftovers from a finished job/probe) are
/// skipped and never treated as an unload answer.
async fn request_worker_unload(worker: &mut WorkerProc, timeout: Duration) -> bool {
    if worker.send(&json!({"type": "Unload"})).await.is_err() {
        return false;
    }
    let deadline = Instant::now() + timeout;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return false;
        }
        match tokio::time::timeout(left, worker.events.recv()).await {
            Ok(Some(WorkerEvent::Unloaded { ok, .. })) => return ok,
            Ok(Some(WorkerEvent::Bye)) | Ok(None) => {
                worker.alive = false;
                return false;
            }
            Ok(Some(_)) => continue,
            Err(_) => return false,
        }
    }
}

/// Release the worker's cached model while no job is active (window closed/
/// hidden). If the worker does not confirm the unload, terminate it and clear
/// the handle so the memory is guaranteed to be freed; the next job or probe
/// respawns a fresh worker.
async fn release_worker_memory(
    state: &Arc<AppState>,
    worker: &mut Option<WorkerProc>,
    reason: &str,
) {
    let Some(w) = worker.as_mut() else {
        set_worker_status(state, |s| {
            s.loaded_model = None;
            s.engine_dir = None;
        });
        return;
    };
    let pid = w.pid;
    if request_worker_unload(w, UNLOAD_ACK_TIMEOUT).await {
        set_worker_status(state, |s| {
            s.loaded_model = None;
            s.engine_dir = None;
            s.stage = "idle".into();
        });
        tracing::info!(
            "Released the inference model from memory ({reason}); worker pid {pid} remains ready"
        );
        return;
    }
    tracing::warn!(
        "Inference worker pid {pid} did not confirm the model unload ({reason}); terminating it to free memory"
    );
    if let Some(mut w) = worker.take() {
        w.kill().await;
    }
    set_worker_status(state, |s| {
        s.alive = false;
        s.pid = None;
        s.session_id = None;
        s.loaded_model = None;
        s.engine_dir = None;
        s.stage = "idle".into();
        s.last_error = Some("Inference worker was stopped to release model memory".into());
    });
}

/// Consume events the worker emits while no job is running (notably
/// `Unloaded` from the worker-side idle/VRAM memory monitor) and mirror them
/// into `WorkerStatus` so the UI does not keep showing a stale loaded model.
fn drain_idle_worker_events(state: &Arc<AppState>, worker: &mut Option<WorkerProc>) {
    let Some(w) = worker.as_mut() else { return };
    while let Ok(ev) = w.events.try_recv() {
        if let WorkerEvent::Unloaded {
            ok,
            reason,
            message,
        } = ev
        {
            if ok {
                tracing::info!("Inference worker unloaded the model ({reason}): {message}");
                set_worker_status(state, |s| {
                    s.loaded_model = None;
                    s.engine_dir = None;
                    if s.stage == "loading" || s.stage == "sampling" {
                        s.stage = "idle".into();
                    }
                });
            } else {
                tracing::debug!(
                    "Inference worker did not unload the model ({reason}): {message}"
                );
            }
        }
        // Leftover responses from finished jobs/probes and monitor noise are
        // ignored here; they are not job outcomes.
    }
}

/// Whether a worker error message looks like a GPU memory/allocation failure
/// that a retry on the CPU backend can overcome.
fn is_gpu_memory_error(message: &str) -> bool {
    let m = message.to_ascii_lowercase();
    const PATTERNS: [&str; 22] = [
        "out of memory",
        "outofmemory",
        "out_of_memory",
        "out of gpu memory",
        "out of device memory",
        "out of vram",
        "gpu memory exhausted",
        "vram exhausted",
        "insufficient vram",
        "not enough vram",
        "bad_alloc",
        "failed to allocate",
        "unable to allocate",
        "could not allocate",
        "cannot allocate",
        "allocation failed",
        "alloc failed",
        "allocate failed",
        "memory allocation failure",
        "not enough memory",
        "insufficient memory",
        "malloc failed",
    ];
    if PATTERNS.iter().any(|p| m.contains(p)) {
        return true;
    }
    // Some GPU backends only report a generic allocation failure naming the
    // device/backend (e.g. `vk::Device::allocateMemory ...`).
    if m.contains("alloc")
        && (m.contains("gpu") || m.contains("vulkan") || m.contains("cuda") || m.contains("device"))
    {
        return true;
    }
    // Standalone "oom" abbreviation (not substrings such as "room"/"zoom").
    m.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| w == "oom")
}

/// Result of the GPU pre-flight checks for one job attempt.
struct GpuPreflight {
    /// Device validated for this attempt (raw engine name, e.g. `Vulkan0`).
    device: String,
    vram_limit_mb: Option<u32>,
    /// Host RAM required for the GPU attempt (working set + weights that must
    /// be offloaded to host RAM for the validated device's free VRAM).
    required_host_ram_mb: u64,
    vram_note: String,
}

/// GPU pre-flight before loading the model: fresh device probe, device
/// selection restricted to the resolved backend and a VRAM/host-RAM check
/// against the working set, minimum resident weights, offloaded weights and
/// safety reserve. Returns `Err(reason)` when the GPU cannot be used for this
/// job; the caller then tries the CPU backend for this attempt instead of
/// failing it. Unknown memory, zero memory and probe failures are never
/// accepted silently.
#[allow(clippy::too_many_arguments)]
fn check_gpu_preflight(
    state: &Arc<AppState>,
    settings: &Settings,
    job: &Job,
    model: &ModelRecord,
    presence: &crate::state::Presence,
    backend_key: &str,
    engine_dir: &Path,
    device: &str,
    avail_ram_mb: u64,
    quiet: bool,
) -> Result<GpuPreflight, String> {
    let devices = state
        .probe_engine_fresh_in(engine_dir, backend_key, presence.session_id)
        .map_err(|e| format!("GPU device probe failed for {backend_key}: {e}"))?;
    let dev = evaluate_gpu_memory(
        &devices,
        backend_key,
        device,
        &job.params,
        model.size_bytes,
        avail_ram_mb,
    )?;
    let free_mb = dev.free_bytes / (1024 * 1024);
    let total_mb = dev.total_bytes / (1024 * 1024);
    let weight_budget_mb = gpu_resident_weight_budget_mb(&job.params, free_mb);
    let required_host_ram_mb =
        gpu_required_host_ram_mb(&job.params, model.size_bytes, weight_budget_mb);
    let mut out = GpuPreflight {
        device: dev.name.clone(),
        vram_limit_mb: None,
        required_host_ram_mb,
        vram_note: format!(
            "{free_mb}/{total_mb} MB free VRAM on {} (weight budget ~{weight_budget_mb} MB, host RAM need {required_host_ram_mb} MB)",
            dev.name
        ),
    };
    if quiet && settings.quiet_gpu_limit_mb > 0 {
        // Stable policy cap (not derived from live free VRAM) so the worker's
        // engine-cache key stays the same across jobs; the engine clamps a
        // positive `max_vram` to live free VRAM itself. Full mode passes no
        // cap and the engine uses a reserve-based `max_vram` (see engine.rs).
        out.vram_limit_mb = Some(settings.quiet_gpu_limit_mb);
    }
    Ok(out)
}

/// Restart the worker when the interactive user session it was launched in
/// is no longer live (for example the user signed out, switched sessions or
/// reconnected with RDP into a new session) or when a worker running in the
/// service session can now be moved into a freshly signed-in user session.
///
/// The replacement is spawned eagerly so the next job or probe uses a worker
/// in the current interactive session.
async fn ensure_live_worker_session(
    state: &Arc<AppState>,
    worker: &mut Option<WorkerProc>,
    restarts: &mut u32,
) {
    let service_session = crate::winsession::current_session_id();
    let Some(old_session) = worker.as_ref().map(|w| w.session) else {
        return;
    };
    let live = crate::winsession::user_sessions_for_service(None);
    if !worker_needs_restart(old_session, &live, service_session) {
        return;
    }
    if let Some(mut w) = worker.take() {
        let _ = tokio::time::timeout(Duration::from_secs(2), w.send(&json!({"type":"Shutdown"}))).await;
        w.kill().await;
    }
    *restarts += 1;
    tracing::warn!(
        "Interactive session for the inference worker changed (worker session {:?}, active user sessions {:?}); restarting worker (restart #{})",
        old_session,
        live,
        *restarts
    );
    set_worker_status(state, |s| {
        s.alive = false;
        s.pid = None;
        s.session_id = None;
        s.stage = "restarting".into();
        s.restarts = *restarts;
    });
    match WorkerProc::spawn(state).await {
        Ok(w) => {
            set_worker_status(state, |s| {
                s.alive = true;
                s.pid = Some(w.pid);
                s.session_id = w.session;
                s.stage = "idle".into();
                s.last_error = None;
            });
            *worker = Some(w);
        }
        Err(e) => {
            tracing::warn!("Worker restart after session change failed: {e}");
            set_worker_status(state, |s| {
                s.alive = false;
                s.pid = None;
                s.last_error = Some(e);
            });
        }
    }
}

/// Sleep for `duration` while still honouring service shutdown (checked every
/// 100 ms), used for worker restart backoff.
async fn sleep_with_shutdown(state: &Arc<AppState>, duration: Duration) {
    let deadline = Instant::now() + duration;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        tokio::time::sleep(left.min(Duration::from_millis(100))).await;
        if state.inner.lock().unwrap().shutdown {
            break;
        }
    }
}

/// Result of tearing down a dead/unusable worker and spawning a replacement.
enum WorkerRestart {
    /// A fresh worker is running and stored in the worker slot.
    Ready,
    /// The replacement could not be spawned; the runner retries on the next job.
    Failed(String),
    /// The service is shutting down; no spawn was attempted.
    Shutdown,
}

/// Kill the current worker (if any), wait the current restart backoff while
/// honouring shutdown and eagerly respawn a fresh worker. Updates
/// `WorkerStatus` and the restart/backoff counters.
async fn respawn_worker_after_failure(
    state: &Arc<AppState>,
    worker: &mut Option<WorkerProc>,
    restarts: &mut u32,
    backoff_ms: &mut u64,
    reason: &str,
) -> WorkerRestart {
    if let Some(mut w) = worker.take() {
        w.kill().await;
    }
    *restarts += 1;
    set_worker_status(state, |s| {
        s.alive = false;
        s.pid = None;
        s.session_id = None;
        s.loaded_model = None;
        s.engine_dir = None;
        s.stage = "restarting".into();
        s.restarts = *restarts;
    });
    let wait_ms = *backoff_ms;
    tracing::warn!(
        "Inference worker restarting in {wait_ms} ms after {reason} (restart #{})",
        *restarts
    );
    sleep_with_shutdown(state, Duration::from_millis(wait_ms)).await;
    if state.inner.lock().unwrap().shutdown {
        return WorkerRestart::Shutdown;
    }
    match WorkerProc::spawn(state).await {
        Ok(w) => {
            set_worker_status(state, |s| {
                s.alive = true;
                s.pid = Some(w.pid);
                s.session_id = w.session;
                s.stage = "idle".into();
                s.restarts = *restarts;
                s.last_error = None;
            });
            *worker = Some(w);
            *backoff_ms = 1500;
            WorkerRestart::Ready
        }
        Err(e) => {
            tracing::warn!("Worker restart failed: {e}; will retry on next job");
            set_worker_status(state, |s| {
                s.alive = false;
                s.pid = None;
                s.session_id = None;
                s.stage = "idle".into();
                s.last_error = Some(e.clone());
            });
            *backoff_ms = (*backoff_ms * 2).min(30_000);
            WorkerRestart::Failed(e)
        }
    }
}

pub async fn run_runner(state: Arc<AppState>, mut rx: mpsc::UnboundedReceiver<JobCommand>) {
    let mut worker: Option<WorkerProc> = None;
    let mut restarts: u32 = 0;
    let mut backoff_ms: u64 = 1500;
    let mut session_tick = tokio::time::interval(Duration::from_secs(5));
    session_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    // The first tick completes immediately; consume it so the first check
    // happens after five seconds or when a command arrives.
    session_tick.tick().await;
    // Frequent tick while idle so asynchronous worker notifications (the
    // worker-side idle/VRAM monitor's `Unloaded` event) update WorkerStatus
    // promptly.
    let mut status_tick = tokio::time::interval(Duration::from_secs(2));
    status_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    status_tick.tick().await;

    loop {
        let cmd = tokio::select! {
            cmd = rx.recv() => cmd,
            _ = status_tick.tick() => {
                drain_idle_worker_events(&state, &mut worker);
                continue;
            }
            _ = session_tick.tick() => {
                ensure_live_worker_session(&state, &mut worker, &mut restarts).await;
                continue;
            }
        };
        let cmd = match cmd {
            Some(c) => c,
            None => break,
        };
        match cmd {
            JobCommand::Shutdown => {
                state.inner.lock().unwrap().shutdown = true;
                if let Some(mut w) = worker.take() {
                    let _ = tokio::time::timeout(Duration::from_secs(2), w.send(&json!({"type":"Shutdown"}))).await;
                    w.kill().await;
                }
                set_worker_status(&state, |s| {
                    s.alive = false;
                    s.pid = None;
                    s.session_id = None;
                    s.stage = "stopped".into();
                });
                break;
            }
            JobCommand::Cancel { job_id } => {
                if let Some(w) = worker.as_mut() {
                    let _ = w.send(&json!({"type":"Cancel","job_id":job_id})).await;
                }
            }
            JobCommand::Pause { job_id, .. } => {
                // No active job is running in the runner loop: stale Pause.
                tracing::debug!("Ignoring Pause for job '{job_id}': no active generation");
            }
            JobCommand::Resume { job_id } => {
                // No active job is running in the runner loop: stale Resume.
                tracing::debug!("Ignoring Resume for job '{job_id}': no active generation");
            }
            JobCommand::PreemptCancel { job_id, reason } => {
                // No active job is running in the runner loop: stale preemption.
                tracing::debug!(
                    "Ignoring PreemptCancel for job '{job_id}' ({reason}): no active generation"
                );
            }
            JobCommand::ReleaseMemory => {
                // Window closed/hid while the runner was idle: unload the cached
                // model from the worker right away (or terminate an
                // unresponsive worker so its memory is freed regardless).
                release_worker_memory(&state, &mut worker, "window closed").await;
            }
            JobCommand::RestartWorker => {
                if let Some(mut w) = worker.take() {
                    let _ = tokio::time::timeout(Duration::from_secs(2), w.send(&json!({"type":"Shutdown"}))).await;
                    w.kill().await;
                }
                restarts += 1;
                set_worker_status(&state, |s| {
                    s.alive = false;
                    s.pid = None;
                    s.session_id = None;
                    s.stage = "restarting".into();
                    s.restarts = restarts;
                    s.last_error = None;
                });
                match WorkerProc::spawn(&state).await {
                    Ok(w) => {
                        set_worker_status(&state, |s| {
                            s.alive = true;
                            s.pid = Some(w.pid);
                            s.session_id = w.session;
                            s.stage = "idle".into();
                            s.restarts = restarts;
                            s.last_error = None;
                        });
                        worker = Some(w);
                    }
                    Err(e) => {
                        tracing::warn!("Inference worker restart requested from the GUI failed: {e}");
                        set_worker_status(&state, |s| {
                            s.alive = false;
                            s.pid = None;
                            s.session_id = None;
                            s.stage = "idle".into();
                            s.last_error = Some(e);
                        });
                    }
                }
            }
            JobCommand::Probe { model_id, model_path, respond } => {
                if state.inner.lock().unwrap().active.is_some() {
                    let _ = respond.send(Err("The inference worker is busy generating an image".into()));
                    continue;
                }
                let res = probe_with_worker(&state, &mut worker, &model_id, &model_path).await;
                if let Ok(name) = &res {
                    tracing::info!("Model {model_id} validated: {name}");
                }
                let _ = respond.send(res);
            }
            JobCommand::Run => loop {
                if state.inner.lock().unwrap().shutdown {
                    return;
                }
                ensure_live_worker_session(&state, &mut worker, &mut restarts).await;
                let Some(job) = state.take_next_job() else { break };
                if worker.is_none() {
                    match WorkerProc::spawn(&state).await {
                        Ok(w) => {
                            set_worker_status(&state, |s| {
                                s.alive = true;
                                s.pid = Some(w.pid);
                                s.session_id = w.session;
                                s.restarts = restarts;
                                s.stage = "idle".into();
                                s.last_error = None;
                            });
                            worker = Some(w);
                            backoff_ms = 1500;
                        }
                        Err(e) => {
                            tracing::error!("Failed to start inference worker: {e}");
                            set_worker_status(&state, |s| {
                                s.alive = false;
                                s.pid = None;
                                s.last_error = Some(e.clone());
                            });
                            fail_job(&state, job, format!("Inference worker failed to start: {e}"));
                            tokio::time::sleep(Duration::from_millis(backoff_ms)).await;
                            backoff_ms = (backoff_ms * 2).min(30_000);
                            break;
                        }
                    }
                }
                // `(job, forced attempt backend)`: the single CPU retry after
                // a GPU failure forces `Some("cpu")` for that attempt only and
                // never rewrites the job's stored params.
                let mut next_job: Option<(Job, Option<&'static str>)> = Some((job, None));
                let mut worker_restart_handled = false;
                let stop = loop {
                    let (current, forced_backend) =
                        next_job.take().expect("job available for attempt");
                    match run_job(
                        &state,
                        worker.as_mut().unwrap(),
                        &mut rx,
                        current,
                        forced_backend,
                    )
                    .await
                    {
                        JobOutcome::Continue => break false,
                        JobOutcome::Stop => break true,
                        JobOutcome::RetryCpu(retry_job) => {
                            // GPU OOM/crash/watchdog timeout: a fresh worker is
                            // required before the single CPU retry.
                            worker_restart_handled = true;
                            match respawn_worker_after_failure(
                                &state,
                                &mut worker,
                                &mut restarts,
                                &mut backoff_ms,
                                "preparing the CPU retry",
                            )
                            .await
                            {
                                WorkerRestart::Ready => {
                                    tracing::warn!(
                                        "Job {}: retrying the generation on the CPU backend with a fresh inference worker",
                                        retry_job.id
                                    );
                                    worker_restart_handled = false;
                                    next_job = Some((*retry_job, Some("cpu")));
                                }
                                WorkerRestart::Shutdown => {
                                    let mut job = *retry_job;
                                    mark_interrupted(
                                        &state,
                                        &mut job,
                                        "Service shutting down while preparing the CPU retry".into(),
                                    );
                                    break true;
                                }
                                WorkerRestart::Failed(e) => {
                                    fail_job(
                                        &state,
                                        *retry_job,
                                        format!(
                                            "The CPU retry could not start because the inference worker failed to restart: {e}"
                                        ),
                                    );
                                    break false;
                                }
                            }
                        }
                    }
                };
                if stop {
                    return;
                }
                let alive = worker.as_ref().map(|w| w.alive).unwrap_or(false);
                if !alive {
                    if !worker_restart_handled {
                        if let WorkerRestart::Shutdown = respawn_worker_after_failure(
                            &state,
                            &mut worker,
                            &mut restarts,
                            &mut backoff_ms,
                            "an unexpected worker exit",
                        )
                        .await
                        {
                            return;
                        }
                    }
                } else {
                    backoff_ms = 1500;
                }
            },
        }
    }
}

/// Run `ProbeModel` on the worker (spawning one when needed).
async fn probe_with_worker(
    state: &Arc<AppState>,
    worker: &mut Option<WorkerProc>,
    _model_id: &str,
    model_path: &str,
) -> Result<String, String> {
    {
        let mut restarts = state.inner.lock().unwrap().worker.restarts;
        ensure_live_worker_session(state, worker, &mut restarts).await;
    }
    if worker.is_none() {
        match WorkerProc::spawn(state).await {
            Ok(w) => {
                set_worker_status(state, |s| {
                    s.alive = true;
                    s.pid = Some(w.pid);
                    s.session_id = w.session;
                    s.stage = "idle".into();
                    s.last_error = None;
                });
                *worker = Some(w);
            }
            Err(e) => return Err(format!("Inference worker failed to start: {e}")),
        }
    }
    let w = worker.as_mut().unwrap();
    let request_id = new_id();
    let settings = state.settings_snapshot();
    let (backend, engine_dir) = state.resolve_backend(&settings, None);
    let threads = if settings.cpu_threads > 0 {
        settings.cpu_threads
    } else {
        4
    };
    let device = state
        .resolve_device(&settings, None, &backend)
        .unwrap_or_default();
    w.send(&json!({
        "type": "ProbeModel",
        "request_id": request_id,
        "model_path": model_path,
        "engine_dir": engine_dir.to_string_lossy(),
        "threads": threads,
        "device": if device.is_empty() { None } else { Some(device) },
        "vae_path": if settings.vae_path.trim().is_empty() { None } else { Some(settings.vae_path.trim().to_string()) },
    }))
    .await?;
    let deadline = Instant::now() + Duration::from_secs(600);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("Timed out while validating the model".into());
        }
        match tokio::time::timeout(left, w.events.recv()).await {
            Ok(Some(WorkerEvent::ProbeResult {
                request_id: rid,
                ok,
                model_name,
                supported,
                message,
            })) => {
                if rid == request_id {
                    return if ok && supported {
                        Ok(model_name)
                    } else {
                        Err(if message.is_empty() {
                            "Model could not be loaded".into()
                        } else {
                            message
                        })
                    };
                }
            }
            Ok(Some(WorkerEvent::Unloaded { ok, reason, message })) => {
                // Asynchronous unload notification; never a probe result.
                tracing::debug!("Worker unload event during probe: ok={ok}, reason={reason}, message={message}");
                if ok {
                    set_worker_status(state, |s| {
                        s.loaded_model = None;
                        s.engine_dir = None;
                    });
                }
                continue;
            }
            Ok(Some(_)) => continue,
            Ok(None) => {
                w.alive = false;
                return Err("Inference worker crashed while validating the model".into());
            }
            Err(_) => return Err("Timed out while validating the model".into()),
        }
    }
}

fn fail_job(state: &Arc<AppState>, mut job: Job, message: String) {
    job.status = JobStatus::Failed;
    job.error = Some(message);
    job.finished_at = Some(now_rfc3339());
    job.stage = "failed".into();
    let _ = state.db.upsert_job(&job);
    let mut inner = state.inner.lock().unwrap();
    inner.active = None;
    inner.last_completed = Some(job);
    let _ = state.settings_snapshot();
}

/// Execute one job on the worker. Returns the outcome for the runner loop.
///
/// A GPU attempt that fails with a GPU memory error, a worker crash or a
/// watchdog timeout is retried once on the CPU backend ([`JobOutcome::RetryCpu`],
/// with a freshly respawned worker); a CPU attempt that fails the same way is
/// failed with an explicit error instead of hanging. All memory checks are
/// enforced regardless of quiet mode or presence boost.
async fn run_job(
    state: &Arc<AppState>,
    worker: &mut WorkerProc,
    rx: &mut mpsc::UnboundedReceiver<JobCommand>,
    mut job: Job,
    forced_backend: Option<&str>,
) -> JobOutcome {
    let started = Instant::now();
    let settings = state.settings_snapshot();
    let model = match state.resolve_model(&settings, Some(&job.params.model_id)) {
        Some(m) => m,
        None => {
            fail_job(state, job, "The selected model file is missing".into());
            return JobOutcome::Continue;
        }
    };
    let backend_override = effective_backend_request(&job.params, forced_backend);
    let (initial_backend, initial_engine_dir) =
        state.resolve_backend(&settings, backend_override);

    // ---- Presence / power policy ----
    // Quiet jobs save CPU, GPU and memory while the user is active. When the
    // user is away or the desktop is locked (but a user is still signed in),
    // background jobs run at full power — after passing every resource check.
    let presence = state.presence();
    let quiet_requested = job.params.quiet || settings.quiet_mode;
    let boosted = quiet_requested && presence.boost;
    let quiet = quiet_requested && !presence.boost;

    // ---- CPU cores / threads ----
    let logical = sysinfo::logical_cpu_count().max(1);
    let sys_mask: u64 = if logical >= 64 { u64::MAX } else { (1u64 << logical) - 1 };
    let selected = wallpaper_core::settings::parse_core_mask(&settings.cpu_cores).unwrap_or(0) & sys_mask;
    let quiet_cores = settings.quiet_threads.clamp(1, 64);
    let (threads, affinity_mask): (u32, u64) = if quiet {
        let qmask = wallpaper_core::settings::quiet_core_mask(&settings.cpu_cores, quiet_cores) & sys_mask;
        let qcount = qmask.count_ones().max(1);
        (qcount.min(quiet_cores).max(1), qmask)
    } else {
        let want_threads = if settings.cpu_threads > 0 { settings.cpu_threads } else { logical };
        let available = if selected != 0 { selected.count_ones() } else { logical };
        (want_threads.min(available).max(1), selected)
    };
    let low_priority = (quiet && settings.quiet_low_priority) || settings.low_priority;

    // Battery policy for background jobs (checked once before any attempt).
    // A job the user explicitly continued anyway is not failed by the soft
    // battery condition; hard memory safety checks below still apply.
    if job.params.is_background()
        && settings.pause_on_battery
        && sysinfo::is_on_battery()
        && !job.resume_override
    {
        fail_job(
            state,
            job,
            "Not started: the machine is running on battery power and 'Pause schedules on battery' is enabled in Settings".into(),
        );
        return JobOutcome::Continue;
    }

    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let output_dir = state.images_dir();
    if let Err(e) = std::fs::create_dir_all(&output_dir) {
        tracing::warn!(
            "Could not create output folder {}: {e}",
            output_dir.display()
        );
    }
    let output_path: PathBuf = output_dir.join(format!("wallpaper-{stamp}-{}.png", short_id()));

    let mut backend_key = initial_backend;
    let mut engine_dir = initial_engine_dir;
    let mut device = String::new();
    let mut preflight_fallback: Option<String> = None;
    // A forced attempt backend (the single CPU retry) ignores the job's GPU
    // device request; otherwise explicit/global device selection is validated.
    let device_request = if forced_backend.is_some() {
        None
    } else {
        job.params.device.as_deref()
    };
    if backend_key == "cpu" {
        match state.resolve_device(&settings, device_request, "cpu") {
            Ok(d) => device = d,
            Err(e) => {
                fail_job(state, job, e);
                return JobOutcome::Continue;
            }
        }
    } else {
        match state.resolve_device(&settings, device_request, &backend_key) {
            Ok(d) => device = d,
            Err(e) => {
                // An unavailable GPU device must not fail the job: fall back
                // to the CPU backend during pre-flight.
                tracing::warn!(
                    "Job {}: GPU device for backend '{backend_key}' is unavailable ({e}); trying the CPU backend",
                    job.id
                );
                preflight_fallback =
                    Some(format!("The selected {backend_key} device is unavailable: {e}"));
            }
        }
    }
    // A CPU retry is available once per job, and only while the attempt is
    // still on a GPU backend (a job whose params already request `cpu`, or a
    // forced CPU retry, must never loop).
    let mut cpu_retry_available = backend_key != "cpu";

    'attempt: loop {
        // Pre-flight may switch this attempt to the CPU backend: low/free
        // VRAM, an unavailable GPU device, a failed device probe or a host-RAM
        // shortage all fall back to the installed CPU engine when that is
        // viable instead of failing the job outright or running blind. The
        // fallback is attempt-local: `job.params` keeps the original
        // backend/device so retries and history are not permanently rewritten.
        if let Some(reason) = preflight_fallback.take() {
            let cpu_dir = state.app_home.join("engines").join("cpu");
            let cpu_dll = cpu_dir.join("stable-diffusion.dll");
            if !cpu_dll.is_file() {
                fail_job(
                    state,
                    job,
                    format!(
                        "{reason} The CPU fallback backend is unavailable: the CPU inference engine is not installed ({} is missing).",
                        cpu_dll.display()
                    ),
                );
                return JobOutcome::Continue;
            }
            tracing::warn!(
                "Job {}: {reason} -> switching this attempt to the CPU backend",
                job.id
            );
            backend_key = "cpu".to_string();
            engine_dir = cpu_dir;
            device.clear();
            cpu_retry_available = false;
        }
        if !engine_dir.join("stable-diffusion.dll").is_file() {
            fail_job(
                state,
                job,
                format!(
                    "The {backend_key} inference engine is not installed (missing {})",
                    engine_dir.join("stable-diffusion.dll").display()
                ),
            );
            return JobOutcome::Continue;
        }
        let on_gpu = backend_key != "cpu";
        let (_total_ram_mb, avail_ram_mb) = sysinfo::quick_memory_mb();

        // GPU memory: fresh probe + VRAM/host-RAM check of the selected device
        // before loading. Any GPU problem switches this attempt to the CPU
        // backend on the next iteration instead of failing the job or
        // proceeding with unknown memory.
        let mut vram_limit_mb: Option<u32> = None;
        let mut vram_note = String::new();
        let mut gpu_host_ram_need_mb: Option<u64> = None;
        if on_gpu {
            match check_gpu_preflight(
                state,
                &settings,
                &job,
                &model,
                &presence,
                &backend_key,
                &engine_dir,
                &device,
                avail_ram_mb,
                quiet,
            ) {
                Ok(gpu) => {
                    vram_limit_mb = gpu.vram_limit_mb;
                    vram_note = gpu.vram_note;
                    gpu_host_ram_need_mb = Some(gpu.required_host_ram_mb);
                    // Use the exact device that was validated (also when the
                    // request was automatic) so the engine cannot pick a
                    // different, unvalidated device.
                    device = gpu.device;
                }
                Err(reason) => {
                    preflight_fallback = Some(reason);
                    continue 'attempt;
                }
            }
        }

        // Host memory check for the backend actually chosen for this attempt.
        // CPU needs the full total estimate (weights + working memory); a GPU
        // attempt needs RAM for its working set plus weights that do not fit
        // in the validated device's free VRAM (offloaded by the engine).
        let ram_need_mb = if on_gpu {
            gpu_host_ram_need_mb.expect("GPU preflight records the host RAM requirement")
        } else {
            cpu_required_ram_mb(&job.params, model.size_bytes)
        };
        if avail_ram_mb == 0 {
            fail_job(
                state,
                job,
                format!(
                    "Could not determine available RAM to start generation on the {backend_key} backend: at least about {ram_need_mb} MB is required (including a {RAM_MARGIN_MB} MB RAM reserve). The job was not started; close memory-heavy applications or lower the resolution."
                ),
            );
            return JobOutcome::Continue;
        }
        if avail_ram_mb < ram_need_mb {
            if on_gpu {
                // The GPU attempt lacks host RAM. Only switch to CPU when the
                // CPU estimate genuinely fits (it usually needs even more
                // RAM); otherwise fail explicitly instead of looping.
                let cpu_need_mb = cpu_required_ram_mb(&job.params, model.size_bytes);
                let cpu_dll_ok = state
                    .app_home
                    .join("engines")
                    .join("cpu")
                    .join("stable-diffusion.dll")
                    .is_file();
                if cpu_dll_ok && avail_ram_mb >= cpu_need_mb {
                    preflight_fallback = Some(format!(
                        "Not enough free host RAM for the {backend_key} GPU backend: {avail_ram_mb} MB available, but about {ram_need_mb} MB is required (working memory + {RAM_MARGIN_MB} MB reserve)"
                    ));
                    continue 'attempt;
                }
                let cpu_reason = if cpu_dll_ok {
                    format!("the CPU backend needs about {cpu_need_mb} MB of RAM")
                } else {
                    "the CPU inference engine is not installed".to_string()
                };
                fail_job(
                    state,
                    job,
                    format!(
                        "Not enough free RAM to start generation on the {backend_key} GPU backend: {avail_ram_mb} MB available, but about {ram_need_mb} MB is required (working memory + {RAM_MARGIN_MB} MB reserve); the CPU fallback is unavailable ({cpu_reason}). The job was stopped instead of hanging. Close memory-heavy applications or lower the resolution."
                    ),
                );
                return JobOutcome::Continue;
            }
            let msg = format!(
                "Not enough free RAM to start generation on the CPU backend: {avail_ram_mb} MB available, but about {ram_need_mb} MB is required (model weights + working memory + {RAM_MARGIN_MB} MB RAM reserve). The job was stopped instead of hanging. Close memory-heavy applications or lower the resolution."
            );
            fail_job(state, job, msg);
            return JobOutcome::Continue;
        }
        tracing::info!(
            "Job {} policy: mode={} ({}{}), backend={}, threads={}, cores=0x{:x}, vram_limit={:?} MB, ram_avail={} MB (need {} MB), {}{}",
            job.id,
            if quiet { "quiet" } else { "full" },
            if boosted { "boosted: " } else { "" },
            presence.detail,
            backend_key,
            threads,
            affinity_mask,
            vram_limit_mb,
            avail_ram_mb,
            ram_need_mb,
            if vram_note.is_empty() { String::new() } else { format!("{vram_note}, ") },
            format!("low_priority={low_priority}")
        );

    set_worker_status(state, |s| {
        s.stage = "loading".into();
        s.engine_dir = Some(engine_dir.to_string_lossy().to_string());
        s.loaded_model = Some(model.file_name.clone());
    });
    {
        let mut inner = state.inner.lock().unwrap();
        if let Some(a) = inner.active.as_mut() {
            a.stage = "loading".into();
            a.progress_step = 0;
            a.progress_total = 0;
            a.worker_pid = Some(worker.pid);
        }
    }

    // Per-job VAE override wins; an empty Studio selection falls back to the
    // global Settings VAE path, and an empty result means the model's built-in
    // VAE. `None` is sent so the worker never passes an empty `vae_path` option
    // to the engine.
    let effective_vae_path = job.params.effective_vae_path(&settings.vae_path);
    let req = json!({
        "type": "Generate",
        "job_id": job.id,
        "params": job.params,
        "model_path": model.path,
        "engine_dir": engine_dir.to_string_lossy(),
        "threads": threads,
        "quiet": quiet,
        "low_priority": low_priority,
        "affinity_mask": affinity_mask,
        "vram_limit_mb": vram_limit_mb,
        "device": if device.is_empty() { None } else { Some(device.clone()) },
        "vae_path": effective_vae_path,
        "output_path": output_path.to_string_lossy(),
    });
    if let Err(e) = worker.send(&req).await {
        mark_interrupted(state, &mut job, format!("Could not send the job to the inference worker: {e}"));
        return JobOutcome::Continue;
    }

    // Watchdog: phases and deadlines are driven only by real stage info.
    // Loading/executing/preparing progress never switches to Sampling and
    // never extends the loading deadline; real sampling/decode progress
    // renews the backend-aware sampling deadline. Unloaded events, responses
    // for other jobs and unrecognized stages never extend it.
    let mut watchdog = Watchdog::new(&backend_key, Instant::now());
    // Pause/preemption state for this attempt. `suspended` mirrors the
    // OS-level suspend of the worker process; paused time is excluded from the
    // watchdog by shifting its deadlines forward when the worker resumes.
    let mut suspended = false;
    let mut paused_at: Option<Instant> = None;
    let mut stage_before_pause = String::new();
    let mut preempt_cancel_reason: Option<String> = None;
    loop {
        let sleep =
            tokio::time::sleep_until(tokio::time::Instant::from_std(watchdog.next_deadline()));
        tokio::pin!(sleep);
        // While the worker process is suspended the watchdog must not fire;
        // its deadlines are shifted forward by the paused duration on resume.
        let watchdog_active = !suspended;
        tokio::select! {
            ev = worker.events.recv() => {
                match ev {
                    Some(WorkerEvent::Unloaded { ok, reason, message }) => {
                        // Asynchronous unload notification (idle/VRAM monitor
                        // or an earlier request). It is never an outcome of the
                        // current job; keep the status accurate and move on.
                        tracing::debug!(
                            "Worker unload event during job {}: ok={ok}, reason={reason}, message={message}",
                            job.id
                        );
                        if ok {
                            set_worker_status(state, |s| s.loaded_model = None);
                        }
                    }
                    Some(WorkerEvent::Loading { job_id: loading_job, backend }) => {
                        if loading_job != job.id && !loading_job.is_empty() {
                            continue;
                        }
                        if suspended {
                            // Buffered event from before the process was
                            // suspended: keep the watchdog phase accurate (its
                            // deadline is shifted on resume) but leave the
                            // paused stage and progress untouched.
                            if !watchdog.cancel_pending() {
                                watchdog.on_loading(Instant::now());
                            }
                            continue;
                        }
                        let cancelling = watchdog.cancel_pending();
                        if !cancelling {
                            watchdog.on_loading(Instant::now());
                            set_worker_status(state, |s| {
                                s.stage = "loading".into();
                                s.loaded_model = Some(model.file_name.clone());
                                s.engine_dir = Some(engine_dir.to_string_lossy().to_string());
                            });
                            update_progress(state, &job.id, "loading", 0, 0, started);
                        } else {
                            // Keep the cancelling stage and the cancel grace
                            // deadline; only mirror the loaded model/engine.
                            set_worker_status(state, |s| {
                                s.loaded_model = Some(model.file_name.clone());
                                s.engine_dir = Some(engine_dir.to_string_lossy().to_string());
                            });
                        }
                        tracing::info!(
                            "Job {}: worker loading model on backend '{}'",
                            job.id,
                            backend
                        );
                    }
                    Some(WorkerEvent::Progress { job_id, stage, step, total }) => {
                        if suspended {
                            // Buffered event from before the process was
                            // suspended: update only the watchdog phase (its
                            // deadline is shifted on resume), keeping the
                            // paused stage and progress untouched.
                            if job_id == job.id && !watchdog.cancel_pending() {
                                let _ = watchdog.on_progress(&stage, Instant::now());
                            }
                            continue;
                        }
                        if job_id == job.id && !watchdog.cancel_pending() {
                            let now = Instant::now();
                            let st = watchdog.on_progress(&stage, now);
                            let display = display_progress_stage(&stage, st);
                            update_progress(state, &job.id, &display, step.max(0) as u32, total.max(0) as u32, started);
                            set_worker_status(state, |s| s.stage = display);
                        }
                    }
                    Some(WorkerEvent::Done { job_id, output_path: out, width, height, seed, model_name, backend, duration_ms }) => {
                        if job_id != job.id { continue; }
                        // A buffered completion can arrive while the worker is
                        // suspended; resume it so the process is not left frozen
                        // for the next job (or stop it if resume fails).
                        let mut worker_usable = true;
                        let mut resume_error: Option<String> = None;
                        if suspended {
                            if let Err(e) = resume_suspended_worker(
                                state,
                                &mut job,
                                worker.pid,
                                &mut watchdog,
                                &mut suspended,
                                &mut paused_at,
                                &mut stage_before_pause,
                                false,
                            ) {
                                tracing::error!(
                                    "Job {}: could not resume the suspended inference worker after completion ({e}); the worker will be restarted",
                                    job.id
                                );
                                worker_usable = false;
                                resume_error = Some(e);
                            }
                        }
                        suspended = false;
                        paused_at = None;
                        stage_before_pause.clear();
                        if watchdog.cancel_pending() {
                            // The generation finished while cancellation was
                            // being delivered. The user asked to cancel, so
                            // discard the result and record a clean cancellation
                            // instead of completing/applying the job.
                            let _ = std::fs::remove_file(&out);
                            tracing::info!(
                                "Job {}: worker finished after cancellation was requested; discarding the result",
                                job.id
                            );
                            finish_cancelled(state, job, preempt_cancel_reason.take(), started);
                            if worker_usable {
                                set_worker_status(state, |s| {
                                    s.stage = "idle".into();
                                    s.loaded_model = Some(model.file_name.clone());
                                    s.engine_dir = Some(engine_dir.to_string_lossy().to_string());
                                    s.last_error = None;
                                });
                            } else {
                                worker.kill().await;
                                worker.alive = false;
                                set_worker_status(state, |s| {
                                    s.alive = false;
                                    s.pid = None;
                                    s.session_id = None;
                                    s.loaded_model = None;
                                    s.engine_dir = None;
                                    s.stage = "restarting".into();
                                    s.last_error = Some(format!(
                                        "Inference worker could not be resumed after completion: {}",
                                        resume_error.as_deref().unwrap_or("unknown error")
                                    ));
                                });
                            }
                            return JobOutcome::Continue;
                        }
                        // Record the actual device used for this attempt (a
                        // fallback attempt has its device cleared), never the
                        // untouched user selection.
                        complete_job(state, &settings, &mut job, &out, width, height, seed, &model_name, &backend, &device, duration_ms);
                        if worker_usable {
                            set_worker_status(state, |s| {
                                s.stage = "idle".into();
                                s.loaded_model = Some(model.file_name.clone());
                                s.engine_dir = Some(engine_dir.to_string_lossy().to_string());
                            });
                        } else {
                            worker.kill().await;
                            worker.alive = false;
                            set_worker_status(state, |s| {
                                s.alive = false;
                                s.pid = None;
                                s.session_id = None;
                                s.loaded_model = None;
                                s.engine_dir = None;
                                s.stage = "restarting".into();
                                s.last_error = Some(format!(
                                    "Inference worker could not be resumed after completion: {}",
                                    resume_error.as_deref().unwrap_or("unknown error")
                                ));
                            });
                        }
                        return JobOutcome::Continue;
                    }
                    Some(WorkerEvent::Error { job_id, message, cancelled }) => {
                        if job_id != job.id && !job_id.is_empty() { continue; }
                        // A buffered error can arrive while the worker is
                        // suspended; resume it (or stop it if resume fails) so
                        // it is not left frozen for the next job.
                        let mut worker_usable = true;
                        let mut resume_error: Option<String> = None;
                        if suspended {
                            if let Err(e) = resume_suspended_worker(
                                state,
                                &mut job,
                                worker.pid,
                                &mut watchdog,
                                &mut suspended,
                                &mut paused_at,
                                &mut stage_before_pause,
                                false,
                            ) {
                                tracing::error!(
                                    "Job {}: could not resume the suspended inference worker after an error ({e}); stopping the worker",
                                    job.id
                                );
                                worker.kill().await;
                                worker.alive = false;
                                worker_usable = false;
                                resume_error = Some(e);
                            }
                        }
                        suspended = false;
                        paused_at = None;
                        stage_before_pause.clear();
                        let was_cancelled = cancelled || watchdog.cancel_pending();
                        if !was_cancelled && can_retry_on_cpu(&backend_key, cpu_retry_available) && is_gpu_memory_error(&message) {
                            // GPU load/generation ran out of memory: unload the
                            // GPU engine and retry the same job once on the CPU
                            // backend (never more than once). Only this
                            // attempt's backend changes; job.params keeps the
                            // original selection.
                            cpu_retry_available = false;
                            tracing::warn!(
                                "Job {}: GPU backend '{backend_key}' failed with a memory allocation error ({message}); unloading the GPU model and retrying on the CPU backend",
                                job.id
                            );
                            let oom_reason = format!(
                                "GPU backend '{backend_key}' ran out of memory or failed to allocate GPU memory ({message})"
                            );
                            if !worker_usable {
                                // Failure to resume left the worker unusable:
                                // the runner respawns it and retries on the CPU.
                                return cpu_retry_or_fail(state, job, &backend_key, oom_reason, started);
                            }
                            if request_worker_unload(worker, UNLOAD_ACK_TIMEOUT).await {
                                set_worker_status(state, |s| {
                                    s.loaded_model = None;
                                    s.engine_dir = None;
                                });
                            } else {
                                tracing::warn!(
                                    "Job {}: inference worker did not confirm the GPU model unload; the CPU retry replaces the cached model (or the worker is restarted if it stopped responding)",
                                    job.id
                                );
                            }
                            if !worker.alive {
                                // The worker died around the OOM error: the
                                // runner respawns it and retries on the CPU.
                                return cpu_retry_or_fail(state, job, &backend_key, oom_reason, started);
                            }
                            let cpu_dir = state.app_home.join("engines").join("cpu");
                            let cpu_dll = cpu_dir.join("stable-diffusion.dll");
                            if !cpu_dll.is_file() {
                                let msg = format!(
                                    "{oom_reason}. The CPU fallback backend is unavailable: the CPU inference engine is not installed ({} is missing).",
                                    cpu_dll.display()
                                );
                                finish_with_error(state, job, msg, false, started);
                                set_worker_status(state, |s| {
                                    s.stage = "idle".into();
                                    s.last_error = Some("see job error".into());
                                });
                                return JobOutcome::Continue;
                            }
                            backend_key = "cpu".to_string();
                            engine_dir = cpu_dir;
                            device.clear();
                            preflight_fallback = None;
                            tracing::warn!("Job {}: retrying generation on the CPU backend", job.id);
                            continue 'attempt;
                        }
                        if was_cancelled {
                            finish_cancelled(state, job, preempt_cancel_reason.take(), started);
                        } else {
                            finish_with_error(state, job, message, false, started);
                        }
                        if worker_usable {
                            set_worker_status(state, |s| {
                                s.stage = "idle".into();
                                s.last_error = if was_cancelled { None } else { Some("see job error".into()) };
                            });
                        } else {
                            worker.kill().await;
                            worker.alive = false;
                            set_worker_status(state, |s| {
                                s.alive = false;
                                s.pid = None;
                                s.session_id = None;
                                s.loaded_model = None;
                                s.engine_dir = None;
                                s.stage = "restarting".into();
                                s.last_error = Some(format!(
                                    "Inference worker could not be resumed after an error: {}",
                                    resume_error.as_deref().unwrap_or("unknown error")
                                ));
                            });
                        }
                        return JobOutcome::Continue;
                    }
                    Some(WorkerEvent::Bye) | None => {
                        // The worker is gone; clear any pause bookkeeping (the
                        // kill path handles a still-existing suspended process).
                        suspended = false;
                        paused_at = None;
                        stage_before_pause.clear();
                        // Also flag the local handle so the runner takes the
                        // restart branch immediately instead of dispatching the
                        // next queued job to a dead worker.
                        worker.alive = false;
                        set_worker_status(state, |s| {
                            s.alive = false;
                            s.pid = None;
                            s.session_id = None;
                            s.loaded_model = None;
                            s.engine_dir = None;
                            s.stage = "restarting".into();
                            s.last_error = Some("Inference worker exited unexpectedly".into());
                        });
                        if watchdog.cancel_pending() {
                            finish_cancelled(state, job, preempt_cancel_reason.take(), started);
                            return JobOutcome::Continue;
                        }
                        if can_retry_on_cpu(&backend_key, cpu_retry_available) {
                            // The retry runs on the CPU backend, so the
                            // remaining attempts can never retry again.
                            let reason = format!(
                                "Inference worker exited unexpectedly (crash or out of memory) while generating on the '{backend_key}' GPU backend"
                            );
                            tracing::warn!("Job {}: {reason}; retrying once on the CPU backend", job.id);
                            return cpu_retry_or_fail(state, job, &backend_key, reason, started);
                        }
                        let msg = if backend_key == "cpu" {
                            "Inference worker exited unexpectedly (crash or out of memory) while generating on the CPU backend. The job was marked interrupted; use Retry to run it again."
                        } else {
                            "Inference worker exited unexpectedly (crash or out of memory). The job was marked interrupted; use Retry to run it again."
                        };
                        mark_interrupted(state, &mut job, msg.into());
                        return JobOutcome::Continue;
                    }
                    Some(_) => {}
                }
            }
            cmd = rx.recv() => {
                match cmd {
                    Some(JobCommand::Cancel { job_id }) => {
                        if job_id == job.id || job_id.is_empty() {
                            // A suspended worker cannot process the Cancel JSON:
                            // resume it first (if resume fails, the grace timeout
                            // kill below still works on a suspended process). The
                            // cancel grace deadline starts after the resume.
                            if suspended {
                                if let Err(e) = resume_suspended_worker(
                                    state,
                                    &mut job,
                                    worker.pid,
                                    &mut watchdog,
                                    &mut suspended,
                                    &mut paused_at,
                                    &mut stage_before_pause,
                                    false,
                                ) {
                                    tracing::warn!(
                                        "Job {}: could not resume suspended inference worker before cancelling ({e}); it will be stopped if it does not respond",
                                        job.id
                                    );
                                }
                            }
                            let now = Instant::now();
                            if watchdog.request_cancel(now) {
                                tracing::info!(
                                    "Job {}: cancellation requested on backend '{}' (phase {:?}); waiting up to {}s for the worker",
                                    job.id,
                                    backend_key,
                                    watchdog.phase,
                                    CANCEL_GRACE_TIMEOUT.as_secs()
                                );
                                update_progress(state, &job.id, "cancelling", 0, 0, started);
                                set_worker_status(state, |s| s.stage = "cancelling".into());
                                if let Err(e) = worker
                                    .send(&json!({"type":"Cancel","job_id":job.id}))
                                    .await
                                {
                                    // The control pipe is already broken: the
                                    // worker cannot acknowledge the cancel, so
                                    // stop it now and record a clean
                                    // cancellation (the runner respawns a
                                    // fresh worker for the next job).
                                    tracing::warn!(
                                        "Job {}: could not forward cancellation to the worker ({e}); stopping it",
                                        job.id
                                    );
                                    worker.kill().await;
                                    worker.alive = false;
                                    set_worker_status(state, |s| {
                                        s.alive = false;
                                        s.pid = None;
                                        s.session_id = None;
                                        s.loaded_model = None;
                                        s.engine_dir = None;
                                        s.stage = "restarting".into();
                                        s.last_error = Some(
                                            "Inference worker was stopped after cancellation"
                                                .into(),
                                        );
                                    });
                                    finish_cancelled(state, job, preempt_cancel_reason.take(), started);
                                    return JobOutcome::Continue;
                                }
                            }
                            // Repeated cancels are idempotent: no second
                            // command and no extension of the grace period.
                        }
                        // Cancelling a different, still-queued job is handled by
                        // the server/state layer.
                    }
                    Some(JobCommand::Shutdown) => {
                        if suspended {
                            if let Err(e) = resume_suspended_worker(
                                state,
                                &mut job,
                                worker.pid,
                                &mut watchdog,
                                &mut suspended,
                                &mut paused_at,
                                &mut stage_before_pause,
                                true,
                            ) {
                                tracing::warn!(
                                    "Job {}: could not resume suspended inference worker before shutdown ({e}); stopping it",
                                    job.id
                                );
                            }
                        }
                        suspended = false;
                        paused_at = None;
                        stage_before_pause.clear();
                        state.inner.lock().unwrap().shutdown = true;
                        let _ = worker.send(&json!({"type":"Cancel","job_id":job.id})).await;
                        // Wait briefly for the worker to acknowledge cancellation.
                        let _ = tokio::time::timeout(Duration::from_secs(3), worker.events.recv()).await;
                        mark_interrupted(state, &mut job, "Service stopped while the job was running".into());
                        return JobOutcome::Stop;
                    }
                    Some(JobCommand::RestartWorker) => {
                        if suspended {
                            if let Err(e) = resume_suspended_worker(
                                state,
                                &mut job,
                                worker.pid,
                                &mut watchdog,
                                &mut suspended,
                                &mut paused_at,
                                &mut stage_before_pause,
                                true,
                            ) {
                                tracing::warn!(
                                    "Job {}: could not resume suspended inference worker before restarting it ({e}); killing it",
                                    job.id
                                );
                            }
                        }
                        suspended = false;
                        paused_at = None;
                        stage_before_pause.clear();
                        worker.kill().await;
                        mark_interrupted(state, &mut job, "Inference worker was restarted while the job was running".into());
                        return JobOutcome::Continue;
                    }
                    Some(JobCommand::ReleaseMemory) => {
                        if suspended {
                            if let Err(e) = resume_suspended_worker(
                                state,
                                &mut job,
                                worker.pid,
                                &mut watchdog,
                                &mut suspended,
                                &mut paused_at,
                                &mut stage_before_pause,
                                true,
                            ) {
                                tracing::warn!(
                                    "Job {}: could not resume suspended inference worker before releasing memory ({e}); it will be stopped",
                                    job.id
                                );
                            }
                        }
                        suspended = false;
                        paused_at = None;
                        stage_before_pause.clear();
                        // Window closed/hid while this job was running: cancel
                        // generation, mark the job interrupted with a clear
                        // message and free the model memory immediately (unload
                        // confirmed by the worker, otherwise terminate it).
                        tracing::info!(
                            "Job {}: window closed; cancelling generation and releasing model memory",
                            job.id
                        );
                        let _ = worker.send(&json!({"type":"Cancel","job_id":job.id})).await;
                        let deadline = Instant::now() + CANCEL_STOP_TIMEOUT;
                        loop {
                            let left = deadline.saturating_duration_since(Instant::now());
                            if left.is_zero() {
                                break;
                            }
                            match tokio::time::timeout(left, worker.events.recv()).await {
                                Ok(Some(WorkerEvent::Done { .. }))
                                | Ok(Some(WorkerEvent::Error { .. })) => break,
                                Ok(Some(WorkerEvent::Bye)) | Ok(None) => {
                                    worker.alive = false;
                                    break;
                                }
                                Ok(Some(_)) => continue,
                                Err(_) => break,
                            }
                        }
                        let unloaded = worker.alive
                            && request_worker_unload(worker, UNLOAD_ACK_TIMEOUT_ACTIVE).await;
                        if worker.alive && !unloaded {
                            tracing::warn!(
                                "Job {}: inference worker did not confirm the unload after cancellation; terminating it to free memory",
                                job.id
                            );
                            worker.kill().await;
                        }
                        let still_alive = worker.alive && unloaded;
                        let pid = worker.pid;
                        let session = worker.session;
                        mark_interrupted(
                            state,
                            &mut job,
                            "Generation was stopped because the Wallpaper AI window was closed; the model was unloaded from memory".into(),
                        );
                        set_worker_status(state, |s| {
                            s.alive = still_alive;
                            s.loaded_model = None;
                            s.engine_dir = None;
                            s.stage = "idle".into();
                            if still_alive {
                                s.pid = Some(pid);
                                s.session_id = session;
                                s.last_error = None;
                            } else {
                                s.pid = None;
                                s.session_id = None;
                            }
                        });
                        return JobOutcome::Continue;
                    }
                    Some(JobCommand::Pause { job_id, reasons }) => {
                        if job_id != job.id {
                            tracing::debug!(
                                "Job {}: Pause for job '{job_id}' ignored (not the active job)",
                                job.id
                            );
                        } else if suspended {
                            tracing::debug!(
                                "Job {}: Pause ignored because the job is already paused",
                                job.id
                            );
                        } else {
                            let (active_stage, worker_stage) = {
                                let inner = state.inner.lock().unwrap();
                                let active_stage = inner
                                    .active
                                    .as_ref()
                                    .filter(|a| a.id == job.id)
                                    .map(|a| a.stage.clone())
                                    .unwrap_or_default();
                                (active_stage, inner.worker.stage.clone())
                            };
                            if watchdog.cancel_pending()
                                || active_stage == "cancelling"
                                || worker_stage == "cancelling"
                            {
                                tracing::debug!(
                                    "Job {}: Pause ignored because cancellation is already in progress",
                                    job.id
                                );
                            } else if worker.pid == 0 || !worker.alive {
                                tracing::warn!(
                                    "Job {}: Pause ignored because the inference worker process is not available",
                                    job.id
                                );
                            } else {
                                match suspend_process(worker.pid) {
                                    Ok(()) => {
                                        suspended = true;
                                        paused_at = Some(Instant::now());
                                        let mut remembered = if !active_stage.is_empty()
                                            && active_stage != "paused"
                                        {
                                            active_stage
                                        } else if !worker_stage.is_empty()
                                            && worker_stage != "paused"
                                            && worker_stage != "cancelling"
                                        {
                                            worker_stage
                                        } else {
                                            String::new()
                                        };
                                        if remembered.is_empty() {
                                            remembered = "sampling".to_string();
                                        }
                                        stage_before_pause = remembered.clone();
                                        let active_job_id = job.id.clone();
                                        set_active_job_paused(
                                            state,
                                            &active_job_id,
                                            &remembered,
                                            &reasons,
                                            &mut job,
                                        );
                                        set_worker_status(state, |s| {
                                            s.stage = "paused".into();
                                        });
                                        tracing::info!(
                                            "Job {}: paused; inference worker pid {} suspended (stage before pause '{}', reasons: [{}], phase {:?}), progress preserved",
                                            job.id,
                                            worker.pid,
                                            stage_before_pause,
                                            reasons.join(", "),
                                            watchdog.phase
                                        );
                                    }
                                    Err(e) => {
                                        tracing::warn!(
                                            "Job {}: could not suspend inference worker pid {} for Pause ({e}); the job keeps running",
                                            job.id,
                                            worker.pid
                                        );
                                    }
                                }
                            }
                        }
                    }
                    Some(JobCommand::Resume { job_id }) => {
                        if job_id != job.id {
                            tracing::debug!(
                                "Job {}: Resume for job '{job_id}' ignored (not the active job)",
                                job.id
                            );
                        } else if !suspended {
                            tracing::debug!(
                                "Job {}: Resume ignored because the job is not paused",
                                job.id
                            );
                        } else {
                            match resume_suspended_worker(
                                state,
                                &mut job,
                                worker.pid,
                                &mut watchdog,
                                &mut suspended,
                                &mut paused_at,
                                &mut stage_before_pause,
                                true,
                            ) {
                                Ok(()) => {}
                                Err(e) => {
                                    tracing::error!(
                                        "Job {}: could not resume paused inference worker pid {} ({e}); stopping the worker and interrupting the job",
                                        job.id,
                                        worker.pid
                                    );
                                    worker.kill().await;
                                    worker.alive = false;
                                    suspended = false;
                                    paused_at = None;
                                    stage_before_pause.clear();
                                    set_worker_status(state, |s| {
                                        s.alive = false;
                                        s.pid = None;
                                        s.session_id = None;
                                        s.loaded_model = None;
                                        s.engine_dir = None;
                                        s.stage = "restarting".into();
                                        s.last_error = Some(format!(
                                            "Inference worker could not be resumed: {e}"
                                        ));
                                    });
                                    mark_interrupted(
                                        state,
                                        &mut job,
                                        format!("Could not resume the paused inference worker: {e}"),
                                    );
                                    return JobOutcome::Continue;
                                }
                            }
                        }
                    }
                    Some(JobCommand::PreemptCancel { job_id, reason }) => {
                        if job_id != job.id {
                            tracing::debug!(
                                "Job {}: PreemptCancel for job '{job_id}' ignored (not the active job): {reason}",
                                job.id
                            );
                        } else if !preempt_cancel_can_start(watchdog.cancel_pending()) {
                            // A user Cancel (or an earlier preemption) already
                            // started cancellation: ignore this queued request
                            // so the original cancel reason/semantics are kept.
                            tracing::debug!(
                                "Job {}: PreemptCancel ignored because cancellation is already in progress: {reason}",
                                job.id
                            );
                        } else {
                            // Resume a suspended worker first so it can receive
                            // and acknowledge the Cancel JSON; the cancel grace
                            // deadline is computed after the resume.
                            if suspended {
                                if let Err(e) = resume_suspended_worker(
                                    state,
                                    &mut job,
                                    worker.pid,
                                    &mut watchdog,
                                    &mut suspended,
                                    &mut paused_at,
                                    &mut stage_before_pause,
                                    false,
                                ) {
                                    tracing::warn!(
                                        "Job {}: could not resume suspended inference worker before automatic cancellation ({e}); it will be stopped if it does not respond",
                                        job.id
                                    );
                                }
                            }
                            preempt_cancel_reason = Some(reason.clone());
                            let now = Instant::now();
                            let first_cancel = watchdog.request_cancel(now);
                            update_progress(state, &job.id, "cancelling", 0, 0, started);
                            job.stage = "cancelling".into();
                            persist_active_job(state, &job.id);
                            set_worker_status(state, |s| s.stage = "cancelling".into());
                            tracing::info!(
                                "Job {}: automatic cancellation requested on backend '{}' (reason: {reason}; phase {:?}; first_request={first_cancel}); waiting up to {}s for the worker",
                                job.id,
                                backend_key,
                                watchdog.phase,
                                CANCEL_GRACE_TIMEOUT.as_secs()
                            );
                            if let Err(e) = worker
                                .send(&json!({"type":"Cancel","job_id":job.id}))
                                .await
                            {
                                tracing::warn!(
                                    "Job {}: could not forward automatic cancellation to the worker ({e}); stopping it",
                                    job.id
                                );
                                worker.kill().await;
                                worker.alive = false;
                                suspended = false;
                                paused_at = None;
                                stage_before_pause.clear();
                                set_worker_status(state, |s| {
                                    s.alive = false;
                                    s.pid = None;
                                    s.session_id = None;
                                    s.loaded_model = None;
                                    s.engine_dir = None;
                                    s.stage = "restarting".into();
                                    s.last_error = Some(
                                        "Inference worker was stopped after automatic cancellation"
                                            .into(),
                                    );
                                });
                                finish_cancelled(
                                    state,
                                    job,
                                    preempt_cancel_reason.take(),
                                    started,
                                );
                                return JobOutcome::Continue;
                            }
                        }
                    }
                    Some(JobCommand::Probe { respond, .. }) => {
                        let _ = respond.send(Err("The inference worker is busy generating an image".into()));
                    }
                    Some(JobCommand::Run) => {}
                    None => {
                        suspended = false;
                        paused_at = None;
                        stage_before_pause.clear();
                        worker.kill().await;
                        mark_interrupted(state, &mut job, "Service shutting down".into());
                        return JobOutcome::Stop;
                    }
                }
            }
            _ = &mut sleep, if watchdog_active => {
                let now = Instant::now();
                if watchdog.cancel_expired(now) {
                    // The worker did not acknowledge cancellation within the
                    // grace period: kill it and record a clean cancellation
                    // (not a failure or watchdog timeout). The runner respawns
                    // a fresh worker for the next job.
                    tracing::warn!(
                        "Job {}: inference worker did not confirm cancellation within {}s; killing it",
                        job.id,
                        CANCEL_GRACE_TIMEOUT.as_secs()
                    );
                    worker.kill().await;
                    worker.alive = false;
                    set_worker_status(state, |s| {
                        s.alive = false;
                        s.pid = None;
                        s.session_id = None;
                        s.loaded_model = None;
                        s.engine_dir = None;
                        s.stage = "restarting".into();
                        s.last_error = Some(
                            "Inference worker was stopped after a cancellation timeout".into(),
                        );
                    });
                    suspended = false;
                    paused_at = None;
                    stage_before_pause.clear();
                    finish_cancelled(state, job, preempt_cancel_reason.take(), started);
                    return JobOutcome::Continue;
                }
                if !watchdog.phase_expired(now) {
                    // Woke up on a deadline that was just renewed or for a
                    // pending cancellation that has not expired yet.
                    continue;
                }
                // Watchdog expired: the worker stopped responding (hung model
                // load / sampling or deadlocked I/O). Terminate it to free GPU
                // and system memory instead of hanging the whole service.
                let phase = watchdog.phase;
                let timeout_msg = phase.timed_out_message(&backend_key);
                tracing::warn!(
                    "Job {}: watchdog timeout on backend '{}' (phase {:?}, no activity for {}s): {timeout_msg}; killing the inference worker",
                    job.id,
                    backend_key,
                    phase,
                    phase.message_timeout(&backend_key).as_secs()
                );
                worker.kill().await;
                worker.alive = false;
                set_worker_status(state, |s| {
                    s.alive = false;
                    s.pid = None;
                    s.session_id = None;
                    s.loaded_model = None;
                    s.engine_dir = None;
                    s.stage = "restarting".into();
                    s.last_error = Some("Inference worker was stopped after a generation timeout".into());
                });
                if can_retry_on_cpu(&backend_key, cpu_retry_available) {
                    // The retry runs on the CPU backend, so the remaining
                    // attempts can never retry again.
                    return cpu_retry_or_fail(state, job, &backend_key, timeout_msg, started);
                }
                // CPU attempt (or no retry left): fail explicitly.
                finish_with_error(state, job, timeout_msg, false, started);
                return JobOutcome::Continue;
            }
        }
    }
    }
}

fn update_progress(state: &Arc<AppState>, job_id: &str, stage: &str, step: u32, total: u32, started: Instant) {
    let elapsed = started.elapsed().as_millis() as u64;
    let mut inner = state.inner.lock().unwrap();
    if let Some(a) = inner.active.as_mut() {
        if a.id == job_id {
            a.stage = stage.to_string();
            if stage != "paused" {
                a.stage_before_pause.clear();
                a.wait_reasons.clear();
            }
            a.progress_step = step;
            a.progress_total = total;
            a.elapsed_ms = elapsed;
        }
    }
}

fn mark_interrupted(state: &Arc<AppState>, job: &mut Job, message: String) {
    job.status = JobStatus::Interrupted;
    job.error = Some(message);
    job.finished_at = Some(now_rfc3339());
    job.stage = "interrupted".into();
    job.stage_before_pause.clear();
    job.wait_reasons.clear();
    let _ = state.db.upsert_job(job);
    let mut inner = state.inner.lock().unwrap();
    inner.active = None;
    inner.last_completed = Some(job.clone());
    inner.worker.alive = false;
}

fn finish_with_error(state: &Arc<AppState>, mut job: Job, message: String, cancelled: bool, started: Instant) {
    job.status = if cancelled { JobStatus::Cancelled } else { JobStatus::Failed };
    job.error = Some(if cancelled { "Cancelled".into() } else { message });
    job.finished_at = Some(now_rfc3339());
    job.stage = if cancelled { "cancelled" } else { "failed" }.into();
    job.stage_before_pause.clear();
    job.wait_reasons.clear();
    job.elapsed_ms = started.elapsed().as_millis() as u64;
    let _ = state.db.upsert_job(&job);
    let mut inner = state.inner.lock().unwrap();
    inner.active = None;
    inner.last_completed = Some(job);
}

/// Update the active job's stage in memory, persist it to the jobs table and
/// mirror it on the local job value. Progress counters are left untouched.
fn set_active_job_stage(state: &Arc<AppState>, job_id: &str, stage: &str, job: &mut Job) {
    job.stage = stage.to_string();
    let snapshot = {
        let mut inner = state.inner.lock().unwrap();
        match inner.active.as_mut() {
            Some(a) if a.id == job_id => {
                a.stage = stage.to_string();
                Some(a.clone())
            }
            _ => None,
        }
    };
    if let Some(snapshot) = snapshot {
        let _ = state.db.upsert_job(&snapshot);
    }
}

/// Mark the active job as paused, remembering the real pipeline stage it was
/// paused at and the concrete waiting conditions that caused the pause, then
/// persist the snapshot and mirror the fields on the runner's local job.
fn set_active_job_paused(
    state: &Arc<AppState>,
    job_id: &str,
    stage_before_pause: &str,
    reasons: &[String],
    job: &mut Job,
) {
    job.stage = "paused".into();
    job.stage_before_pause = stage_before_pause.to_string();
    job.wait_reasons = reasons.to_vec();
    let snapshot = {
        let mut inner = state.inner.lock().unwrap();
        match inner.active.as_mut() {
            Some(a) if a.id == job_id => {
                a.stage = "paused".into();
                a.stage_before_pause = stage_before_pause.to_string();
                a.wait_reasons = reasons.to_vec();
                Some(a.clone())
            }
            _ => None,
        }
    };
    if let Some(snapshot) = snapshot {
        let _ = state.db.upsert_job(&snapshot);
    }
}

/// Persist the current in-memory active job snapshot to the jobs table.
fn persist_active_job(state: &Arc<AppState>, job_id: &str) {
    let snapshot = {
        let inner = state.inner.lock().unwrap();
        inner
            .active
            .as_ref()
            .filter(|a| a.id == job_id)
            .cloned()
    };
    if let Some(snapshot) = snapshot {
        let _ = state.db.upsert_job(&snapshot);
    }
}

/// Whether an incoming `PreemptCancel` may start cancellation. If a cancel
/// request is already pending (for example a user Cancel), preemption is
/// superseded and must be ignored so the original cancellation reason and
/// semantics are preserved.
fn preempt_cancel_can_start(cancel_pending: bool) -> bool {
    !cancel_pending
}

/// Error/status message for a cancelled job. Ordinary user cancellation keeps
/// the existing `"Cancelled"` text; automatic preemption records its reason.
fn cancelled_error_message(preempt_reason: Option<&str>) -> String {
    match preempt_reason {
        Some(reason) => {
            let reason = reason.trim();
            if reason.is_empty() {
                "Cancelled automatically".into()
            } else {
                format!("Cancelled automatically: {reason}")
            }
        }
        None => "Cancelled".into(),
    }
}

/// Finish a job as cancelled (user cancel or automatic preemption), recording
/// any preemption reason in `Job.error` (persisted to the jobs table and
/// exposed as `last_completed`). Mirrors `finish_with_error(..., true, ...)`.
fn finish_cancelled(
    state: &Arc<AppState>,
    mut job: Job,
    preempt_reason: Option<String>,
    started: Instant,
) {
    job.status = JobStatus::Cancelled;
    job.error = Some(cancelled_error_message(preempt_reason.as_deref()));
    job.finished_at = Some(now_rfc3339());
    job.stage = "cancelled".into();
    job.stage_before_pause.clear();
    job.wait_reasons.clear();
    job.elapsed_ms = started.elapsed().as_millis() as u64;
    let _ = state.db.upsert_job(&job);
    let mut inner = state.inner.lock().unwrap();
    inner.active = None;
    inner.last_completed = Some(job);
}

/// Resume a suspended inference worker process, clear the pause bookkeeping
/// and shift the watchdog deadlines by the paused duration so phase/cancel
/// timeouts exclude the paused time. On success optionally restores the
/// pre-pause stage. Pause bookkeeping is cleared even when resuming fails so
/// callers can proceed to cancel/kill the worker without stale paused state.
#[allow(clippy::too_many_arguments)]
fn resume_suspended_worker(
    state: &Arc<AppState>,
    job: &mut Job,
    pid: u32,
    watchdog: &mut Watchdog,
    suspended: &mut bool,
    paused_at: &mut Option<Instant>,
    stage_before_pause: &mut String,
    restore_stage: bool,
) -> Result<(), String> {
    if !*suspended {
        return Ok(());
    }
    let paused_for = paused_at.take().map(|t| t.elapsed()).unwrap_or_default();
    match resume_process(pid) {
        Ok(()) => {
            *suspended = false;
            watchdog.shift_deadlines(paused_for);
            let remembered = if stage_before_pause.is_empty() {
                "sampling".to_string()
            } else {
                std::mem::take(stage_before_pause)
            };
            job.stage_before_pause.clear();
            job.wait_reasons.clear();
            if restore_stage {
                let job_id = job.id.clone();
                job.stage = remembered.clone();
                let snapshot = {
                    let mut inner = state.inner.lock().unwrap();
                    match inner.active.as_mut() {
                        Some(a) if a.id == job_id => {
                            a.stage = remembered.clone();
                            a.stage_before_pause.clear();
                            a.wait_reasons.clear();
                            Some(a.clone())
                        }
                        _ => None,
                    }
                };
                if let Some(snapshot) = snapshot {
                    let _ = state.db.upsert_job(&snapshot);
                }
                set_worker_status(state, |s| s.stage = remembered.clone());
            }
            tracing::info!(
                "Job {}: resumed inference worker pid {pid} after {:.1}s paused{}",
                job.id,
                paused_for.as_secs_f64(),
                if restore_stage {
                    format!("; stage restored to '{remembered}'")
                } else {
                    String::new()
                }
            );
            Ok(())
        }
        Err(e) => {
            *suspended = false;
            stage_before_pause.clear();
            tracing::warn!(
                "Job {}: could not resume inference worker pid {pid} after {:.1}s paused: {e}",
                job.id,
                paused_for.as_secs_f64()
            );
            Err(e)
        }
    }
}

/// Hand a job whose GPU attempt failed and whose worker is dead/unusable to
/// the CPU backend: keep the job's stored params untouched, keep the active
/// job coherent and return [`JobOutcome::RetryCpu`] so the runner respawns
/// the worker and runs the job once more with an attempt-local CPU override
/// (the CPU feasibility/RAM checks run again in the next attempt). When the
/// CPU engine is not installed the job fails with an explicit error including
/// `reason`.
///
/// Callers guarantee the one-retry policy: the retry flag has already been
/// cleared and the retry is resolved with a forced `cpu` backend, so the CPU
/// attempt can never enter a retry path again. Because `job.params` keeps the
/// original GPU backend/device, a later manual retry of the job can use the
/// GPU again.
fn cpu_retry_or_fail(
    state: &Arc<AppState>,
    mut job: Job,
    backend_key: &str,
    reason: String,
    started: Instant,
) -> JobOutcome {
    let cpu_dir = state.app_home.join("engines").join("cpu");
    let cpu_dll = cpu_dir.join("stable-diffusion.dll");
    if !cpu_dll.is_file() {
        let msg = format!(
            "{reason}. The CPU fallback backend is unavailable: the CPU inference engine is not installed ({} is missing).",
            cpu_dll.display()
        );
        finish_with_error(state, job, msg, false, started);
        set_worker_status(state, |s| {
            s.stage = "idle".into();
            s.loaded_model = None;
            s.engine_dir = None;
            s.last_error = Some("see job error".into());
        });
        return JobOutcome::Continue;
    }
    tracing::warn!(
        "Job {}: GPU backend '{backend_key}' failed ({reason}); retrying the job once on the CPU backend with a fresh worker",
        job.id
    );
    job.stage = "loading".into();
    let _ = state.db.upsert_job(&job);
    {
        let mut inner = state.inner.lock().unwrap();
        if let Some(a) = inner.active.as_mut() {
            if a.id == job.id {
                a.stage = "loading".into();
                a.progress_step = 0;
                a.progress_total = 0;
                a.worker_pid = None;
            }
        }
    }
    set_worker_status(state, |s| {
        s.stage = "restarting".into();
        s.loaded_model = None;
        s.engine_dir = None;
    });
    JobOutcome::RetryCpu(Box::new(job))
}

#[allow(clippy::too_many_arguments)]
fn complete_job(
    state: &Arc<AppState>,
    settings: &Settings,
    job: &mut Job,
    output_path: &str,
    width: u32,
    height: u32,
    seed: i64,
    model_name: &str,
    backend: &str,
    device: &str,
    duration_ms: u64,
) {
    let history = HistoryRecord {
        id: new_id(),
        job_id: job.id.clone(),
        prompt: job.params.prompt.clone(),
        negative_prompt: job.params.negative_prompt.clone(),
        model_id: job.params.model_id.clone(),
        model_name: model_name.to_string(),
        backend: backend.to_string(),
        device: device.trim().to_string(),
        seed,
        width,
        height,
        steps: job.params.steps,
        cfg_scale: job.params.cfg_scale,
        sampler: job.params.sampler.clone(),
        created_at: now_rfc3339(),
        image_path: output_path.to_string(),
        duration_ms,
        status: "completed".into(),
        error: String::new(),
    };
    if let Err(e) = state.db.insert_history(&history) {
        tracing::error!("Failed to save history record: {e}");
    }
    // Apply the configured history limit immediately after a new completion.
    state.enforce_history_limit();
    // Mark the LoRA adapters used by this completed job as engine-validated.
    for l in &job.params.loras {
        if l.lora_id.is_empty() {
            continue;
        }
        if let Some(mut rec) = state.db.get_lora(&l.lora_id) {
            if rec.status != "ready" {
                rec.status = "ready".into();
                rec.message = format!("Validated: applied by the engine with weight {}", l.weight);
                let _ = state.db.upsert_lora(&rec);
            }
        }
    }
    // Refresh model metadata after a successful load.
    if let Some(mut m) = state.db.get_model(&job.params.model_id) {
        if m.status != "ready" || m.family != model_name {
            m.status = "ready".into();
            m.family = model_name.to_string();
            m.message.clear();
            let _ = state.db.upsert_model(&m);
        }
    }
    job.status = JobStatus::Completed;
    job.image_path = Some(output_path.to_string());
    job.history_id = Some(history.id.clone());
    job.finished_at = Some(now_rfc3339());
    job.stage = "completed".into();
    job.stage_before_pause.clear();
    job.wait_reasons.clear();
    job.progress_step = job.params.steps;
    job.progress_total = job.params.steps;
    job.elapsed_ms = duration_ms;
    let _ = state.db.upsert_job(job);

    let wants_apply = job.params.auto_apply
        || (job.params.source.starts_with("schedule") && settings.apply_after_scheduled)
        || (job.params.source == "manual" && settings.apply_after_manual);
    // Never apply to the desktop of a different user than the one who started the job.
    let owner_ok = state.can_apply_for_job(&job.id);
    if wants_apply && !owner_ok {
        tracing::info!(
            "Job {} finished but its wallpaper was not applied: no matching interactive user session is active",
            job.id
        );
    }
    let should_apply = wants_apply && owner_ok;

    {
        let mut inner = state.inner.lock().unwrap();
        inner.active = None;
        inner.last_completed = Some(job.clone());
        if !should_apply {
            // nothing else to do
        }
    }
    state.refresh_summaries();
    tracing::info!(
        "Job {} completed in {} ms: {} ({}x{}, seed {})",
        job.id,
        duration_ms,
        output_path,
        width,
        height,
        seed
    );
    let current_settings = state.settings_snapshot();
    let mut completion = CompletionOutcome::GeneratedOnly;
    if should_apply {
        let target = resolve_wallpaper_target(
            if job.params.wallpaper_target.trim().is_empty() {
                None
            } else {
                Some(job.params.wallpaper_target.as_str())
            },
            &current_settings.wallpaper_target,
        );
        let path = output_path.to_string();
        if target.applies_desktop() {
            state.push_action(WallpaperActionKind::Apply {
                path: path.clone(),
                monitor_id: settings.wallpaper_monitor.clone(),
                fit: settings.wallpaper_fit.clone(),
            });
            completion = CompletionOutcome::AppliedDesktop;
        }
        if target.applies_lock() {
            state.push_action(WallpaperActionKind::ApplyLockScreen { path });
            if completion == CompletionOutcome::GeneratedOnly {
                completion = CompletionOutcome::AppliedLockOnly;
            }
        }
        tracing::info!(
            "Applied job {} wallpaper to target '{}'",
            job.id,
            target.as_str()
        );
    }
    if let Some(notify) = completion_notify(
        job,
        current_settings.notifications_enabled,
        &current_settings.language,
        completion,
    ) {
        state.push_action(notify);
    }
}

/// What happened to a completed job's image, used to pick the notification text
/// and whether an undo or "set wallpaper" button is offered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CompletionOutcome {
    /// The image was generated but not applied as wallpaper.
    GeneratedOnly,
    /// The desktop (or both desktop and lock screen) was updated; undo can
    /// restore the previous desktop wallpaper.
    AppliedDesktop,
    /// Only the lock screen was updated; there is no desktop wallpaper to undo.
    AppliedLockOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NotificationLang {
    En,
    Ru,
}

/// `LANG_RUSSIAN` primary language id in a Windows LANGID.
const LANG_RUSSIAN: u16 = 0x19;

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
    fn GetSystemDefaultUILanguage() -> u16;
}

/// Windows UI language id of the current user (0 when unavailable).
fn system_ui_language_id() -> u16 {
    #[cfg(windows)]
    unsafe {
        let user = GetUserDefaultUILanguage();
        if user != 0 {
            user
        } else {
            GetSystemDefaultUILanguage()
        }
    }
    #[cfg(not(windows))]
    {
        0
    }
}

/// Resolve `Settings.language` (`auto`, `en`, `ru`) for desktop
/// notifications. `auto` follows the Windows display language like the GUI,
/// falling back to English when it is not Russian.
fn resolve_notification_lang(setting: &str) -> NotificationLang {
    match setting.trim().to_ascii_lowercase().as_str() {
        "ru" => NotificationLang::Ru,
        "en" => NotificationLang::En,
        _ => {
            let lang = system_ui_language_id();
            if lang != 0 && lang & 0x03ff == LANG_RUSSIAN {
                NotificationLang::Ru
            } else {
                NotificationLang::En
            }
        }
    }
}

/// Resolved notification language code (`"ru"` or `"en"`) for the agent-side
/// live progress toast, using the same setting / Windows UI language fallback
/// as completion notifications.
pub(crate) fn notification_language_code(setting: &str) -> &'static str {
    match resolve_notification_lang(setting) {
        NotificationLang::Ru => "ru",
        NotificationLang::En => "en",
    }
}

/// Collapse whitespace and keep the prompt short enough for a toast body.
fn notification_prompt(prompt: &str) -> String {
    let collapsed = prompt.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return "Wallpaper AI".into();
    }
    if collapsed.chars().count() <= 100 {
        return collapsed;
    }
    let mut out: String = collapsed.chars().take(99).collect();
    out.push('…');
    out
}

/// Desktop notification raised when a job finishes. Only quiet/background jobs
/// notify; ordinary foreground generation in the open GUI window stays silent.
/// The quiet job's live progress popup in the agent is driven separately by the
/// service's poll response. The returned action carries localized text, the
/// generated image preview path, an undo button label when the desktop
/// wallpaper was applied, and a "set wallpaper" button (`apply_label` +
/// `apply_job_id`) when the image was not applied to the desktop.
pub(crate) fn completion_notify(
    job: &Job,
    notifications_enabled: bool,
    language: &str,
    outcome: CompletionOutcome,
) -> Option<WallpaperActionKind> {
    if !notifications_enabled || !job.params.is_background() {
        return None;
    }
    let lang = resolve_notification_lang(language);
    let (title, undo_label, apply_label, apply_job_id) = match (lang, outcome) {
        (NotificationLang::Ru, CompletionOutcome::AppliedDesktop) => (
            "Обои обновлены",
            Some("Отменить применение"),
            None,
            None,
        ),
        (NotificationLang::Ru, CompletionOutcome::AppliedLockOnly) => (
            "Экран блокировки обновлён",
            None,
            Some("Установить обои"),
            Some(job.id.clone()),
        ),
        (NotificationLang::Ru, CompletionOutcome::GeneratedOnly) => (
            "Изображение готово",
            None,
            Some("Установить обои"),
            Some(job.id.clone()),
        ),
        (NotificationLang::En, CompletionOutcome::AppliedDesktop) => (
            "Wallpaper updated",
            Some("Undo apply"),
            None,
            None,
        ),
        (NotificationLang::En, CompletionOutcome::AppliedLockOnly) => (
            "Lock screen updated",
            None,
            Some("Set wallpaper"),
            Some(job.id.clone()),
        ),
        (NotificationLang::En, CompletionOutcome::GeneratedOnly) => (
            "Image generated",
            None,
            Some("Set wallpaper"),
            Some(job.id.clone()),
        ),
    };
    let image_path = job
        .image_path
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(str::to_string);
    Some(WallpaperActionKind::Notify {
        title: title.into(),
        body: notification_prompt(&job.params.prompt),
        image_path,
        undo_label: undo_label.map(str::to_string),
        apply_label: apply_label.map(str::to_string),
        apply_job_id,
    })
}

/// Shared helper used by the scheduler loops to build a job's params.
/// `prompt_negative` is the chosen prompt-list entry's negative prompt, if any;
/// precedence is entry negative (non-empty trimmed) > schedule negative
/// (non-empty trimmed) > global settings negative prompt.
pub fn schedule_params(
    schedule: &Schedule,
    settings: &Settings,
    prompt: String,
    prompt_negative: Option<String>,
) -> GenerationParams {
    let p = &schedule.params;
    // `None` = follow the global defaults and inherit the LoRAs bound to the
    // model; `Some(list)` = explicit per-schedule override (an empty list
    // disables LoRAs for this schedule entirely).
    let (loras, use_model_loras) = match &p.loras {
        Some(list) => (list.clone(), false),
        None => (settings.default_loras.clone(), true),
    };
    let negative_prompt = prompt_negative
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            if schedule.negative_prompt.trim().is_empty() {
                None
            } else {
                Some(schedule.negative_prompt.clone())
            }
        })
        .unwrap_or_else(|| settings.negative_prompt.clone());
    GenerationParams {
        prompt,
        negative_prompt,
        model_id: p
            .model_id
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| settings.default_model_id.clone()),
        width: p.width.filter(|v| *v >= 64).unwrap_or(settings.width),
        height: p.height.filter(|v| *v >= 64).unwrap_or(settings.height),
        steps: p.steps.filter(|v| *v > 0).unwrap_or(settings.steps),
        cfg_scale: p.cfg_scale.unwrap_or(settings.cfg_scale),
        seed: p.seed.unwrap_or(-1),
        sampler: p.sampler.clone().unwrap_or_else(|| settings.sampler.clone()),
        scheduler: settings.scheduler.clone(),
        backend: p
            .backend
            .clone()
            .map(|b| b.trim().to_ascii_lowercase())
            .filter(|b| !b.is_empty()),
        device: None,
        quiet: p.quiet || settings.quiet_mode || matches!(schedule.mode.as_str(), "interval" | "idle"),
        auto_apply: p.apply_wallpaper || settings.apply_after_scheduled,
        wallpaper_target: resolve_wallpaper_target(
            p.wallpaper_target.as_deref(),
            &settings.wallpaper_target,
        )
        .as_str()
        .to_string(),
        source: format!("schedule:{}", schedule.id),
        schedule_id: Some(schedule.id.clone()),
        // Automatic schedule fires stay background work; manual "Run now"
        // clears this in schedule_run_params(true).
        manual: false,
        loras,
        use_model_loras,
        vae_path: p.vae_path.clone(),
        vae_decode: p.vae_decode,
        fit_to_desktop: settings.auto_fit_desktop,
        allow_upscale: settings.upscale_to_desktop,
        target_width: 0,
        target_height: 0,
    }
}

/// Why a scheduled or triggered background job could not be enqueued.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FireError {
    /// Not enough free GPU/RAM memory to run the job right now (transient:
    /// the caller defers the occurrence or retries later without advancing
    /// schedule state or consuming a trigger cooldown).
    Memory(String),
    /// Any other enqueue failure (invalid params, missing model/engine, quiet
    /// memory budget, ...).
    Other(String),
}

impl FireError {
    /// User-facing reason.
    pub fn message(&self) -> &str {
        match self {
            FireError::Memory(m) | FireError::Other(m) => m,
        }
    }
}

/// Build the generation params for a schedule run. `manual` marks an explicit
/// "Run now" request: it keeps the schedule prompt/options and metadata but is
/// not background work, so automatic pre-run conditions, preemption, battery
/// pausing and user-switch cancellation do not apply to it.
pub fn schedule_run_params(
    schedule: &Schedule,
    settings: &Settings,
    rng: &mut impl rand::Rng,
    manual: bool,
) -> GenerationParams {
    let pick = sched::pick_schedule_prompt_with_override(
        schedule,
        &settings.hemisphere,
        &settings.season_override,
        rng,
    );
    let mut params = schedule_params(schedule, &settings, pick.prompt, Some(pick.negative_prompt));
    params.manual = manual;
    params
}

/// Automatic schedule fire from the scheduler loop. Returns
/// `Err(FireError::Memory(_))` when memory is insufficient right now so the
/// caller can defer or skip the occurrence without losing the schedule;
/// `Err(FireError::Other(_))` for hard enqueue failures.
pub fn fire_schedule(
    state: &Arc<AppState>,
    schedule: &Schedule,
    rng: &mut impl rand::Rng,
) -> Result<(), FireError> {
    fire_schedule_with(state, schedule, rng, false)
}

/// Manual "Run now" fire. Automatic pre-run conditions (idle/locked/CPU/GPU/
/// RAM/battery/scheduler pause) are bypassed; only real feasibility failures
/// (missing model/engine, not enough memory, validation) are reported.
pub fn fire_schedule_manual(
    state: &Arc<AppState>,
    schedule: &Schedule,
    rng: &mut impl rand::Rng,
) -> Result<(), FireError> {
    fire_schedule_with(state, schedule, rng, true)
}

fn fire_schedule_with(
    state: &Arc<AppState>,
    schedule: &Schedule,
    rng: &mut impl rand::Rng,
    manual: bool,
) -> Result<(), FireError> {
    let settings = state.settings_snapshot();
    let params = schedule_run_params(schedule, &settings, rng, manual);
    let check_params = params.clone();
    if let Some(reason) = state.memory_refusal(&check_params) {
        if manual {
            tracing::info!("Manual run of schedule '{}' blocked: {reason}", schedule.name);
        } else {
            tracing::info!("Schedule '{}' deferred: {reason}", schedule.name);
        }
        return Err(FireError::Memory(reason));
    }
    let priority = if manual { 0 } else { 1 };
    match state.enqueue_job(params, priority) {
        Ok(job) => {
            if manual {
                tracing::info!("Manual run of schedule '{}' queued job {}", schedule.name, job.id);
            } else {
                tracing::info!("Schedule '{}' queued job {}", schedule.name, job.id);
            }
            Ok(())
        }
        Err(e) => {
            // Memory may have changed between the pre-check and enqueue (or a
            // GPU fallback to CPU was not viable any more): classify a memory
            // refusal as transient so the occurrence is deferred/skipped
            // instead of being lost on a hard error.
            if let Some(reason) = state.memory_refusal(&check_params) {
                if manual {
                    tracing::info!("Manual run of schedule '{}' blocked: {reason}", schedule.name);
                } else {
                    tracing::info!("Schedule '{}' deferred: {reason}", schedule.name);
                }
                return Err(FireError::Memory(reason));
            }
            tracing::warn!("Schedule '{}' could not enqueue a job: {e}", schedule.name);
            Err(FireError::Other(e))
        }
    }
}

#[allow(dead_code)]
pub fn unused_request_marker(_: WorkerRequest) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::gpu_required_vram_mb;

    fn sample_settings() -> Settings {
        let mut s = Settings::default();
        s.prompt = "global prompt".into();
        s.negative_prompt = "global negative".into();
        s.width = 512;
        s.height = 512;
        s.steps = 20;
        s.cfg_scale = 7.0;
        s.sampler = "euler".into();
        s.scheduler = "auto".into();
        s.auto_fit_desktop = true;
        s.upscale_to_desktop = false;
        s.default_loras = vec![LoraRef::new("global-lora", 0.8)];
        s
    }

    fn sample_schedule(params: ScheduleParams) -> Schedule {
        let mut params = params;
        if params.time.trim().is_empty() {
            params.time = "09:00".into();
        }
        Schedule {
            id: "sched-1".into(),
            name: "Test".into(),
            mode: "daily".into(),
            enabled: true,
            prompt: "schedule prompt".into(),
            negative_prompt: String::new(),
            params,
            next_run_at: None,
            last_run_at: None,
            created_at: String::new(),
        }
    }

    fn test_device(name: &str, backend: &str, free_mb: u64, total_mb: u64) -> DeviceInfo {
        DeviceInfo {
            id: name.to_ascii_lowercase(),
            name: name.to_string(),
            description: String::new(),
            backend: backend.to_string(),
            free_bytes: free_mb * 1024 * 1024,
            total_bytes: total_mb * 1024 * 1024,
            available: true,
            unavailable_reason: String::new(),
        }
    }

    fn params_at(width: u32, height: u32) -> GenerationParams {
        let mut p = GenerationParams::default();
        p.width = width;
        p.height = height;
        p
    }

    #[test]
    fn vram_precheck_allows_8gb_card_for_sdxl_1080p_with_offload() {
        // VRAM floor = GPU working set (3049 MB at 1080p) + minimum resident
        // model weights (25% of the model) + 256 MB reserve. The engine's
        // auto_fit offloads the remaining weights to host RAM, which is
        // checked separately against the offloaded share.
        let params = params_at(1920, 1080);
        let model_2g = 2048u64 * 1024 * 1024;
        let required = gpu_required_vram_mb(&params, model_2g);
        assert_eq!(required, 3049 + 2048 / 4 + 256);
        assert_eq!(required, 3817);

        // An 8 GB card reporting 7107 MB free fits a 1080p 2 GiB SDXL model
        // with all weights resident in VRAM (budget 3802 MB > 2048 MB).
        let free_mb = 7107;
        let budget = gpu_resident_weight_budget_mb(&params, free_mb);
        assert_eq!(budget, 7107 - (3049 + 256));
        assert_eq!(budget, 3802);
        let host_need = gpu_required_host_ram_mb(&params, model_2g, budget);
        assert_eq!(host_need, 3049 + 0 + 256);
        assert_eq!(host_need, 3305);
        let gpu = vec![test_device("Vulkan0", "vulkan", free_mb, 8187)];
        let dev = evaluate_gpu_memory(&gpu, "vulkan", "", &params, model_2g, 16384)
            .expect("8 GB card must accept 1080p SDXL 2 GiB model");
        assert_eq!(dev.name, "Vulkan0");

        // Larger SDXL-family weights also pass (6.6 GiB and 4.3 GiB models):
        // floors 4994 MB / 4405 MB at 7107 MB free, with more weights offloaded
        // to host RAM and counted there.
        let model_66 = 6758u64 * 1024 * 1024;
        assert_eq!(gpu_required_vram_mb(&params, model_66), 4994);
        let host_need_66 = gpu_required_host_ram_mb(&params, model_66, budget);
        assert_eq!(host_need_66, 3049 + (6758 - 3802) + 256);
        assert!(evaluate_gpu_memory(&gpu, "vulkan", "", &params, model_66, 16384).is_ok());
        let model_43 = 4403u64 * 1024 * 1024;
        assert_eq!(gpu_required_vram_mb(&params, model_43), 4405);
        assert!(evaluate_gpu_memory(&gpu, "vulkan", "", &params, model_43, 16384).is_ok());

        // Exactly the floor is accepted; with that little free VRAM the weight
        // budget equals the minimum 25% resident share, the rest is offloaded
        // and counted against host RAM.
        let tight = vec![test_device("Vulkan0", "vulkan", required, 8188)];
        let tight_budget = gpu_resident_weight_budget_mb(&params, required);
        assert_eq!(tight_budget, 512);
        let tight_host = gpu_required_host_ram_mb(&params, model_2g, tight_budget);
        assert_eq!(tight_host, 3049 + (2048 - 512) + 256);
        assert_eq!(tight_host, 4841);
        assert!(evaluate_gpu_memory(&tight, "vulkan", "", &params, model_2g, 16384).is_ok());

        // One MB below the floor (or a 1 GB-free card) is refused with the
        // measured numbers; the runner then falls back to CPU.
        let short = vec![test_device("Vulkan0", "vulkan", required - 1, 8188)];
        let msg = evaluate_gpu_memory(&short, "vulkan", "", &params, model_2g, 16384)
            .expect_err("below the VRAM floor must be rejected");
        assert!(msg.contains(&format!("{} MB free VRAM", required - 1)), "{msg}");
        assert!(msg.contains(&format!("{required} MB is required")), "{msg}");
        assert!(msg.contains("256 MB reserve"), "{msg}");
        let tiny = vec![test_device("Vulkan0", "vulkan", 1024, 8192)];
        assert!(evaluate_gpu_memory(&tiny, "vulkan", "", &params, model_2g, 16384).is_err());

        // Host RAM must cover offloaded weights plus the GPU working set.
        let low_ram = evaluate_gpu_memory(&gpu, "vulkan", "", &params, model_66, 6000)
            .expect_err("insufficient host RAM for offload must be rejected");
        assert!(low_ram.contains("6000 MB free host RAM"), "{low_ram}");
        assert!(low_ram.contains(&format!("{host_need_66} MB is required")), "{low_ram}");

        // Unknown memory (total == 0), missing/wrong-backend devices and
        // unknown host RAM are refused, never silently accepted.
        let unknown = vec![test_device("Vulkan0", "vulkan", 0, 0)];
        assert!(evaluate_gpu_memory(&unknown, "vulkan", "", &params, model_2g, 16384).is_err());
        let cpu_only = vec![test_device("CPU", "cpu", 16384, 16384)];
        assert!(evaluate_gpu_memory(&cpu_only, "vulkan", "", &params, model_2g, 16384).is_err());
        assert!(evaluate_gpu_memory(&[], "vulkan", "", &params, model_2g, 16384).is_err());
        assert!(evaluate_gpu_memory(&gpu, "vulkan", "", &params, model_2g, 0).is_err());

        // A 512x512 job on a 512 MiB model needs 1280 + 128 + 256 = 1664 MB.
        let small_params = params_at(512, 512);
        let small_model = 512u64 * 1024 * 1024;
        assert_eq!(gpu_required_vram_mb(&small_params, small_model), 1664);
        let small_gpu = vec![test_device("Vulkan0", "vulkan", 2048, 8192)];
        assert!(evaluate_gpu_memory(&small_gpu, "vulkan", "", &small_params, small_model, 16384)
            .is_ok());
        assert!(evaluate_gpu_memory(&tiny, "vulkan", "", &small_params, small_model, 16384)
            .is_err());
    }

    #[test]
    fn watchdog_load_progress_never_enters_sampling_or_extends_load_timeout() {
        let t0 = Instant::now();
        let mut w = Watchdog::new("vulkan", t0);
        assert_eq!(w.phase, WatchPhase::Starting);
        assert_eq!(w.next_deadline(), t0 + JOB_START_TIMEOUT);

        // Worker reported Loading: the full load timeout starts now.
        let t_load = t0 + Duration::from_secs(10);
        w.on_loading(t_load);
        assert_eq!(w.phase, WatchPhase::Loading);
        let load_deadline = t_load + JOB_LOAD_TIMEOUT;
        assert_eq!(w.next_deadline(), load_deadline);

        // Tensor loading progress (including a final 100%) only updates the UI
        // stage: it never switches to Sampling and never extends the deadline.
        for secs in [20u64, 30, 880] {
            let t = t_load + Duration::from_secs(secs);
            assert_eq!(w.on_progress("loading", t), "loading");
            assert_eq!(w.phase, WatchPhase::Loading);
            assert_eq!(w.next_deadline(), load_deadline);
            assert!(!w.phase_expired(t));
        }
        // executing/preparing are load-time stages as well.
        for stage in ["executing", "preparing"] {
            let t = t_load + Duration::from_secs(60);
            assert_eq!(w.on_progress(stage, t), "loading");
            assert_eq!(w.phase, WatchPhase::Loading);
            assert_eq!(w.next_deadline(), load_deadline);
        }
        // Repeated Loading events do not renew the deadline either.
        w.on_loading(t_load + Duration::from_secs(60));
        assert_eq!(w.next_deadline(), load_deadline);
        // The full loading timeout still applies from the first Loading.
        assert!(!w.phase_expired(load_deadline - Duration::from_secs(1)));
        assert!(w.phase_expired(load_deadline));
    }

    #[test]
    fn watchdog_loading_progress_from_starting_starts_full_load_timeout() {
        let t0 = Instant::now();
        let mut w = Watchdog::new("cpu", t0);
        // Cached engine: no worker Loading event; the first event is loading
        // progress from lazy residual weight loading inside generate().
        let t1 = t0 + Duration::from_secs(5);
        assert_eq!(w.on_progress("loading", t1), "loading");
        assert_eq!(w.phase, WatchPhase::Loading);
        let d = t1 + JOB_LOAD_TIMEOUT;
        assert_eq!(w.next_deadline(), d);
        // A second loading tick must not extend the deadline.
        assert_eq!(w.on_progress("loading", t1 + Duration::from_secs(30)), "loading");
        assert_eq!(w.next_deadline(), d);
    }

    #[test]
    fn watchdog_sampling_is_backend_aware_and_renewed_only_by_real_work() {
        let t0 = Instant::now();
        // GPU: 180s sampling stall timeout.
        let mut gpu = Watchdog::new("vulkan", t0);
        let t1 = t0 + Duration::from_secs(5);
        assert_eq!(gpu.on_progress("sampling", t1), "sampling");
        assert_eq!(gpu.phase, WatchPhase::Sampling);
        assert_eq!(gpu.next_deadline(), t1 + JOB_SAMPLE_STALL_TIMEOUT);
        assert_eq!(gpu.next_deadline(), t1 + Duration::from_secs(180));
        // The next real sampling step renews the deadline.
        let t2 = t1 + Duration::from_secs(60);
        assert_eq!(gpu.on_progress("sampling", t2), "sampling");
        assert_eq!(gpu.next_deadline(), t2 + JOB_SAMPLE_STALL_TIMEOUT);
        // Loading progress after sampling never regresses the phase or renews
        // the deadline, and neither does an unknown stage.
        assert_eq!(gpu.on_progress("loading", t2 + Duration::from_secs(10)), "sampling");
        assert_eq!(gpu.phase, WatchPhase::Sampling);
        assert_eq!(gpu.next_deadline(), t2 + JOB_SAMPLE_STALL_TIMEOUT);
        assert_eq!(gpu.on_progress("mystery", t2 + Duration::from_secs(20)), "sampling");
        assert_eq!(gpu.next_deadline(), t2 + JOB_SAMPLE_STALL_TIMEOUT);
        assert!(!gpu.phase_expired(t2 + JOB_SAMPLE_STALL_TIMEOUT - Duration::from_secs(1)));
        assert!(gpu.phase_expired(t2 + JOB_SAMPLE_STALL_TIMEOUT));

        // Unknown stages in Starting/Loading never switch the phase.
        let mut unknown = Watchdog::new("vulkan", t0);
        unknown.on_loading(t0 + Duration::from_secs(1));
        let unknown_deadline = unknown.next_deadline();
        assert_eq!(unknown.on_progress("mystery", t0 + Duration::from_secs(100)), "loading");
        assert_eq!(unknown.phase, WatchPhase::Loading);
        assert_eq!(unknown.next_deadline(), unknown_deadline);

        // CPU: 600s sampling stall timeout (a single 1080p CPU step can take
        // well over a minute); the old 180s GPU limit would kill it.
        let mut cpu = Watchdog::new("cpu", t0);
        let t1 = t0 + Duration::from_secs(5);
        assert_eq!(cpu.on_progress("sampling", t1), "sampling");
        assert_eq!(cpu.phase, WatchPhase::Sampling);
        assert_eq!(cpu.next_deadline(), t1 + JOB_SAMPLE_STALL_TIMEOUT_CPU);
        assert_eq!(cpu.next_deadline(), t1 + Duration::from_secs(600));
        assert!(!cpu.phase_expired(t1 + Duration::from_secs(180)));
        assert!(cpu.phase_expired(t1 + Duration::from_secs(600)));

        // Post-sampling decode stages are real work: switch to Sampling and
        // renew the backend-aware deadline.
        let mut decode = Watchdog::new("vulkan", t0);
        decode.on_loading(t0 + Duration::from_secs(1));
        let t2 = t0 + Duration::from_secs(100);
        assert_eq!(decode.on_progress("vae_decode", t2), "sampling");
        assert_eq!(decode.phase, WatchPhase::Sampling);
        assert_eq!(decode.next_deadline(), t2 + JOB_SAMPLE_STALL_TIMEOUT);
        for stage in ["tiling", "vae_encode", "vae_decode", "audio_decode", "video_upscale"] {
            assert_eq!(classify_progress_stage(stage), StageClass::Decode);
        }
        assert_eq!(classify_progress_stage("sampling"), StageClass::Sampling);
        for stage in ["loading", "executing", "preparing", " Loading "] {
            assert_eq!(classify_progress_stage(stage), StageClass::Loading);
        }
        assert_eq!(classify_progress_stage("something-else"), StageClass::Other);
    }

    #[test]
    fn display_progress_stage_keeps_real_pipeline_stage_for_ui() {
        // Post-sampling work maps to watchdog "sampling" but the UI must show
        // the actual pipeline stage.
        for stage in ["tiling", "vae_encode", "vae_decode", "audio_decode", "video_upscale"] {
            assert_eq!(display_progress_stage(stage, "sampling"), stage);
        }
        assert_eq!(display_progress_stage("sampling", "sampling"), "sampling");
        // Load-time stages are shown as reported while loading.
        for stage in ["loading", "executing", "preparing", "compiling", "saving"] {
            let raw = stage.to_ascii_lowercase();
            assert_eq!(display_progress_stage(stage, "loading"), raw);
        }
        // Concrete post-sampling stages are still shown while the watchdog
        // stays in its coarse "sampling" phase.
        for stage in ["saving", "compiling", "executing", "preparing"] {
            assert_eq!(display_progress_stage(stage, "sampling"), stage);
        }
        // A late loading tick never regresses an active sampling phase; unknown
        // stages fall back to the watchdog's current stage.
        assert_eq!(display_progress_stage("loading", "sampling"), "sampling");
        assert_eq!(display_progress_stage("mystery", "sampling"), "sampling");
        assert_eq!(display_progress_stage("mystery", "loading"), "loading");
        // Empty/mixed-case input is normalized.
        assert_eq!(display_progress_stage("  VAE_Decode ", "sampling"), "vae_decode");
        assert_eq!(display_progress_stage("", "loading"), "loading");
    }

    #[test]
    fn watchdog_cancel_grace_is_idempotent_and_suspends_phase_timeouts() {
        let t0 = Instant::now();
        let mut w = Watchdog::new("cpu", t0);
        assert!(!w.cancel_pending());
        let tc = t0 + Duration::from_secs(1);
        assert!(w.request_cancel(tc));
        assert!(w.cancel_pending());
        let cancel_deadline = tc + CANCEL_GRACE_TIMEOUT;
        assert_eq!(w.next_deadline(), cancel_deadline);
        // Repeated cancels are idempotent and never extend the grace period.
        assert!(!w.request_cancel(tc + Duration::from_secs(2)));
        assert!(!w.request_cancel(tc + Duration::from_secs(3)));
        assert_eq!(w.next_deadline(), cancel_deadline);
        // While a cancel is pending the phase timeouts are suspended; only the
        // cancel grace deadline can expire.
        assert!(!w.phase_expired(t0 + JOB_LOAD_TIMEOUT + Duration::from_secs(10)));
        assert!(!w.cancel_expired(cancel_deadline - Duration::from_millis(1)));
        assert!(w.cancel_expired(cancel_deadline));
    }

    #[test]
    fn watchdog_shift_deadlines_excludes_paused_time() {
        let t0 = Instant::now();
        let mut w = Watchdog::new("vulkan", t0);
        let phase_deadline = t0 + JOB_START_TIMEOUT;
        assert_eq!(w.next_deadline(), phase_deadline);

        // Shifting forward by a paused duration moves the phase deadline and
        // leaves the timeout unchanged otherwise.
        let paused = Duration::from_secs(45);
        w.shift_deadlines(paused);
        assert_eq!(w.deadline, phase_deadline + paused);
        assert_eq!(w.next_deadline(), phase_deadline + paused);
        assert!(!w.phase_expired(phase_deadline + paused - Duration::from_millis(1)));
        assert!(w.phase_expired(phase_deadline + paused));

        // Zero shift is a no-op.
        let before = w.next_deadline();
        w.shift_deadlines(Duration::ZERO);
        assert_eq!(w.next_deadline(), before);

        // A pending cancel grace deadline is shifted as well.
        let t1 = t0 + paused + Duration::from_secs(5);
        w.on_loading(t1);
        let load_deadline = t1 + JOB_LOAD_TIMEOUT;
        assert_eq!(w.deadline, load_deadline);
        assert!(w.request_cancel(t1));
        let cancel_deadline = t1 + CANCEL_GRACE_TIMEOUT;
        assert_eq!(w.next_deadline(), cancel_deadline);
        w.shift_deadlines(Duration::from_secs(7));
        assert_eq!(w.deadline, load_deadline + Duration::from_secs(7));
        assert_eq!(
            w.cancel_deadline,
            Some(cancel_deadline + Duration::from_secs(7))
        );
        assert_eq!(
            w.next_deadline(),
            cancel_deadline + Duration::from_secs(7)
        );
        assert!(!w.cancel_expired(cancel_deadline + Duration::from_secs(6)));
        assert!(w.cancel_expired(cancel_deadline + Duration::from_secs(7)));
    }

    #[test]
    fn preempt_cancel_reason_is_recorded_without_changing_user_cancel_text() {
        // A queued PreemptCancel only starts cancellation when no cancel is
        // already pending; a prior user Cancel must keep its own semantics.
        assert!(preempt_cancel_can_start(false));
        assert!(!preempt_cancel_can_start(true));
        let t0 = Instant::now();
        let mut watchdog = Watchdog::new("vulkan", t0);
        assert!(preempt_cancel_can_start(watchdog.cancel_pending()));
        assert!(watchdog.request_cancel(t0));
        assert!(!preempt_cancel_can_start(watchdog.cancel_pending()));

        assert_eq!(cancelled_error_message(None), "Cancelled");
        assert_eq!(
            cancelled_error_message(Some("Critical RAM shortage")),
            "Cancelled automatically: Critical RAM shortage"
        );
        assert_eq!(
            cancelled_error_message(Some("  low memory  ")),
            "Cancelled automatically: low memory"
        );
        assert_eq!(
            cancelled_error_message(Some("   ")),
            "Cancelled automatically"
        );
    }

    #[test]
    fn attempt_fallback_keeps_original_backend_and_single_cpu_retry() {
        let mut params = GenerationParams::default();
        params.backend = Some("vulkan".into());
        params.device = Some("vulkan0".into());
        // Normal attempts use the stored selection; the single CPU retry
        // overrides it for that attempt only without touching params.
        assert_eq!(effective_backend_request(&params, None), Some("vulkan"));
        assert_eq!(effective_backend_request(&params, Some("cpu")), Some("cpu"));
        assert_eq!(params.backend.as_deref(), Some("vulkan"));
        assert_eq!(params.device.as_deref(), Some("vulkan0"));
        assert_eq!(effective_backend_request(&GenerationParams::default(), None), None);
        // A GPU attempt may retry once on CPU; a CPU/forced-CPU attempt never
        // enters the CPU retry path again.
        assert!(can_retry_on_cpu("vulkan", true));
        assert!(can_retry_on_cpu("cuda", true));
        assert!(!can_retry_on_cpu("cpu", true));
        assert!(!can_retry_on_cpu("vulkan", false));
    }

    #[test]
    fn gpu_memory_error_patterns_classify_oom_only() {
        for msg in [
            "CUDA error: out of memory",
            "Generation failed: OUT_OF_MEMORY (cudaMalloc)",
            "vk::Device::allocateMemory: ErrorOutOfMemory",
            "ggml_vulkan: Device memory allocation failed",
            "Failed to allocate Vulkan buffer of 2048 MB",
            "unable to allocate GPU buffer",
            "std::bad_alloc",
            "CUDA malloc failed",
            "ggml_cuda: insufficient VRAM for model weights",
            "device allocation failed",
            "CUDA OOM while loading the model",
        ] {
            assert!(is_gpu_memory_error(msg), "expected GPU memory error: {msg}");
        }
        for msg in [
            "Generation cancelled",
            "Model file not found: C:\\models\\x.safetensors",
            "Failed to load model: unsupported format",
            "The device 'CUDA0' is not available for the vulkan backend",
            "No CUDA device is available in this process session",
            "Failed to register progress callback: ERROR",
            "LoRA weight must be a finite number",
            "Inference worker exited unexpectedly",
            "room for improvement",
        ] {
            assert!(!is_gpu_memory_error(msg), "unexpected GPU memory error: {msg}");
        }
    }

    #[test]
    fn worker_restart_follows_interactive_session_liveness() {
        // Console-mode services never restart workers for session reasons.
        assert!(!worker_needs_restart(None, &[1], 1));
        assert!(!worker_needs_restart(Some(1), &[], 1));
        // RDP bug scenario: service in session 0, worker launched in the
        // active RDP session 1; session 1 stays live.
        assert!(!worker_needs_restart(Some(1), &[1], 0));
        // Worker in session 1 while another session (2) is live: restart.
        assert!(worker_needs_restart(Some(1), &[2], 0));
        // Worker in the service session while a user session is live: move it.
        assert!(worker_needs_restart(None, &[1], 0));
        // Nobody signed in: a service-session worker is kept (CPU jobs).
        assert!(!worker_needs_restart(None, &[], 0));
        // No live user session: a session worker is stale and replaced (or
        // falls back to the service session until a user signs in again).
        assert!(worker_needs_restart(Some(1), &[], 0));
    }

    #[test]
    fn schedule_params_defaults_to_global_options() {
        let settings = sample_settings();
        let sched = sample_schedule(ScheduleParams::default());
        let p = schedule_params(&sched, &settings, "hello".into(), None);
        assert_eq!(p.source, "schedule:sched-1");
        assert_eq!(p.schedule_id.as_deref(), Some("sched-1"));
        assert!(p.backend.is_none());
        assert_eq!(p.negative_prompt, "global negative");
        assert_eq!((p.width, p.height, p.steps), (512, 512, 20));
        assert_eq!(p.cfg_scale, 7.0);
        assert_eq!(p.sampler, "euler");
        assert_eq!(p.loras, vec![LoraRef::new("global-lora", 0.8)]);
        assert!(p.fit_to_desktop);
        assert!(!p.allow_upscale);
        assert!(!p.quiet);
        assert!(!p.manual);
        assert!(p.is_background());
    }

    #[test]
    fn manual_schedule_run_is_not_background_and_keeps_schedule_metadata() {
        let mut settings = sample_settings();
        settings.quiet_mode = true;
        let interval = Schedule {
            mode: "interval".into(),
            params: ScheduleParams {
                interval_minutes: 30,
                quiet: true,
                require_idle: true,
                require_locked: true,
                max_cpu_percent: 10.0,
                max_gpu_percent: 10.0,
                min_free_ram_mb: 4096,
                ..Default::default()
            },
            ..sample_schedule(ScheduleParams::default())
        };
        let mut rng = rand::thread_rng();
        let auto = schedule_run_params(&interval, &settings, &mut rng, false);
        assert!(!auto.manual);
        assert!(auto.is_background(), "automatic schedule runs stay background work");
        let manual = schedule_run_params(&interval, &settings, &mut rng, true);
        assert!(manual.manual);
        assert!(!manual.is_background(), "manual Run now must never be background work");
        // Schedule metadata/options are still preserved for the manual run.
        assert_eq!(manual.source, "schedule:sched-1");
        assert_eq!(manual.schedule_id.as_deref(), Some("sched-1"));
        assert!(manual.quiet);
        assert_eq!(manual.prompt, "schedule prompt");
    }

    #[test]
    fn schedule_params_honor_per_schedule_overrides() {
        let mut settings = sample_settings();
        settings.upscale_to_desktop = true;
        let params = ScheduleParams {
            backend: Some(" Vulkan ".into()),
            model_id: Some("model-2".into()),
            loras: Some(vec![LoraRef::new("own-lora", 0.4)]),
            width: Some(768),
            height: Some(432),
            steps: Some(12),
            cfg_scale: Some(5.5),
            seed: Some(42),
            sampler: Some("dpm++2m".into()),
            quiet: true,
            apply_wallpaper: true,
            require_idle: true,
            min_idle_minutes: Some(5),
            require_locked: true,
            max_cpu_percent: 25.0,
            min_free_ram_mb: 1024,
            ..Default::default()
        };
        let sched = sample_schedule(params.clone());
        assert!(sched.validate().is_ok());
        let p = schedule_params(&sched, &settings, "override".into(), None);
        assert_eq!(p.backend.as_deref(), Some("vulkan"));
        assert_eq!(p.model_id, "model-2");
        assert_eq!(p.loras, vec![LoraRef::new("own-lora", 0.4)]);
        assert_eq!((p.width, p.height, p.steps, p.seed), (768, 432, 12, 42));
        assert_eq!(p.cfg_scale, 5.5);
        assert_eq!(p.sampler, "dpm++2m");
        assert!(p.quiet);
        assert!(p.auto_apply);
        assert!(p.fit_to_desktop);
        assert!(p.allow_upscale);

        let mut disabled_loras = params.clone();
        disabled_loras.loras = Some(Vec::new());
        let p2 = schedule_params(&sample_schedule(disabled_loras), &settings, "x".into(), None);
        assert!(p2.loras.is_empty());

        let mut empty_backend = params.clone();
        empty_backend.backend = Some("  ".into());
        let p3 = schedule_params(&sample_schedule(empty_backend), &settings, "x".into(), None);
        assert!(p3.backend.is_none());
    }

    #[test]
    fn schedule_params_propagate_vae_override_and_runner_falls_back_to_global() {
        let mut settings = sample_settings();
        settings.vae_path = "C:\\vae\\global.safetensors".into();

        // Default schedule: follow the global Settings VAE path, auto decode.
        let p = schedule_params(&sample_schedule(ScheduleParams::default()), &settings, "x".into(), None);
        assert!(p.vae_path.is_none());
        assert_eq!(p.vae_decode, VaeDecodeMode::Auto);
        assert_eq!(
            p.effective_vae_path(&settings.vae_path).as_deref(),
            Some("C:\\vae\\global.safetensors")
        );

        // Per-schedule override wins for both path and decode mode.
        let mut own = ScheduleParams::default();
        own.vae_path = Some("  C:\\vae\\own.ckpt  ".into());
        own.vae_decode = VaeDecodeMode::Full;
        let p2 = schedule_params(&sample_schedule(own), &settings, "x".into(), None);
        assert_eq!(p2.vae_path.as_deref(), Some("  C:\\vae\\own.ckpt  "));
        assert_eq!(p2.vae_decode, VaeDecodeMode::Full);
        assert_eq!(
            p2.effective_vae_path(&settings.vae_path).as_deref(),
            Some("C:\\vae\\own.ckpt")
        );

        // Explicit empty override selects the model's built-in VAE and never
        // sends the global path or an empty string to the engine.
        let mut builtin = ScheduleParams::default();
        builtin.vae_path = Some("  ".into());
        let p3 = schedule_params(&sample_schedule(builtin), &settings, "x".into(), None);
        assert_eq!(p3.effective_vae_path(&settings.vae_path), None);

        // Empty global + no override resolves to the built-in VAE.
        settings.vae_path.clear();
        assert_eq!(p.effective_vae_path(&settings.vae_path), None);
    }

    #[test]
    fn schedule_params_negative_prompt_precedence() {
        let settings = sample_settings();

        // No entry negative, no schedule negative -> global negative.
        let sched = sample_schedule(ScheduleParams::default());
        let p = schedule_params(&sched, &settings, "p".into(), None);
        assert_eq!(p.negative_prompt, "global negative");
        // Blank entry negative is ignored.
        let p = schedule_params(&sched, &settings, "p".into(), Some("   ".into()));
        assert_eq!(p.negative_prompt, "global negative");

        // Schedule negative beats global; blank schedule negative falls back.
        let mut with_sched_neg = sample_schedule(ScheduleParams::default());
        with_sched_neg.negative_prompt = "schedule negative".into();
        let p = schedule_params(&with_sched_neg, &settings, "p".into(), None);
        assert_eq!(p.negative_prompt, "schedule negative");
        let p = schedule_params(&with_sched_neg, &settings, "p".into(), Some("  ".into()));
        assert_eq!(p.negative_prompt, "schedule negative");
        with_sched_neg.negative_prompt = "   ".into();
        let p = schedule_params(&with_sched_neg, &settings, "p".into(), None);
        assert_eq!(p.negative_prompt, "global negative");

        // Entry negative wins over both schedule and global negatives.
        let p = schedule_params(
            &with_sched_neg,
            &settings,
            "p".into(),
            Some("entry negative".into()),
        );
        assert_eq!(p.negative_prompt, "entry negative");
    }

    #[test]
    fn schedule_validation_rejects_bad_backend_loras_and_conditions() {
        let mut bad = ScheduleParams::default();
        bad.backend = Some("opencl".into());
        assert!(sample_schedule(bad).validate().is_err());

        let mut bad = ScheduleParams::default();
        bad.backend = Some("cpu".into());
        assert!(sample_schedule(bad).validate().is_ok());

        let mut bad = ScheduleParams::default();
        bad.loras = Some(vec![LoraRef::new("a", 9.0)]);
        assert!(sample_schedule(bad).validate().is_err());

        let mut bad = ScheduleParams::default();
        bad.max_cpu_percent = 150.0;
        assert!(sample_schedule(bad).validate().is_err());

        let mut bad = ScheduleParams::default();
        bad.min_idle_minutes = Some(0);
        assert!(sample_schedule(bad).validate().is_err());
    }

    fn notify_test_job(prompt: &str, source: &str, quiet: bool) -> Job {
        let mut params = GenerationParams::default();
        params.prompt = prompt.into();
        params.source = source.into();
        params.quiet = quiet;
        Job {
            id: "job-1".into(),
            status: JobStatus::Completed,
            priority: 0,
            params,
            created_at: String::new(),
            started_at: None,
            finished_at: None,
            error: None,
            image_path: Some(r"C:\Users\user\Pictures\Wallpaper AI\job-1.png".into()),
            history_id: None,
            attempts: 1,
            stage: "completed".into(),
            progress_step: 0,
            progress_total: 0,
            elapsed_ms: 0,
            worker_pid: None,
            wait_reasons: Vec::new(),
            stage_before_pause: String::new(),
            resume_override: false,
        }
    }

    #[test]
    fn completion_notify_is_gated_to_quiet_and_background_jobs() {
        // Foreground manual GUI generation never raises a desktop notification.
        let manual = notify_test_job("a cat", "manual", false);
        for outcome in [
            CompletionOutcome::GeneratedOnly,
            CompletionOutcome::AppliedDesktop,
            CompletionOutcome::AppliedLockOnly,
        ] {
            assert!(completion_notify(&manual, true, "en", outcome).is_none());
            assert!(completion_notify(&manual, true, "ru", outcome).is_none());
        }

        // Quiet/background jobs notify when the setting is enabled.
        for (source, quiet) in [
            ("manual", true),
            ("tray", false),
            ("schedule:s1", false),
            ("idle", false),
            ("lock", false),
        ] {
            let job = notify_test_job("a cat", source, quiet);
            match completion_notify(&job, true, "en", CompletionOutcome::AppliedDesktop) {
                Some(WallpaperActionKind::Notify {
                    title,
                    body,
                    image_path,
                    undo_label,
                    apply_label,
                    apply_job_id,
                }) => {
                    assert_eq!(title, "Wallpaper updated");
                    assert_eq!(body, "a cat");
                    assert_eq!(
                        image_path.as_deref(),
                        Some(r"C:\Users\user\Pictures\Wallpaper AI\job-1.png")
                    );
                    assert_eq!(undo_label.as_deref(), Some("Undo apply"));
                    assert!(apply_label.is_none());
                    assert!(apply_job_id.is_none());
                }
                other => {
                    panic!("expected updated notification for {source}/{quiet}, got {other:?}")
                }
            }
            match completion_notify(&job, true, "en", CompletionOutcome::GeneratedOnly) {
                Some(WallpaperActionKind::Notify {
                    title,
                    body,
                    image_path,
                    undo_label,
                    apply_label,
                    apply_job_id,
                }) => {
                    assert_eq!(title, "Image generated");
                    assert_eq!(body, "a cat");
                    assert!(image_path.is_some());
                    assert!(undo_label.is_none());
                    assert_eq!(apply_label.as_deref(), Some("Set wallpaper"));
                    assert_eq!(apply_job_id.as_deref(), Some("job-1"));
                }
                other => {
                    panic!("expected generated notification for {source}/{quiet}, got {other:?}")
                }
            }
            assert!(
                completion_notify(&job, false, "en", CompletionOutcome::AppliedDesktop).is_none()
            );
        }
    }

    #[test]
    fn completion_notify_is_localized_and_offers_undo_only_for_desktop_apply() {
        let job = notify_test_job("  Beautiful  park\nwith bench  ", "schedule:s1", false);

        match completion_notify(&job, true, "ru", CompletionOutcome::AppliedDesktop) {
            Some(WallpaperActionKind::Notify {
                title,
                body,
                image_path,
                undo_label,
                apply_label,
                apply_job_id,
            }) => {
                assert_eq!(title, "Обои обновлены");
                assert_eq!(body, "Beautiful park with bench");
                assert_eq!(
                    image_path.as_deref(),
                    Some(r"C:\Users\user\Pictures\Wallpaper AI\job-1.png")
                );
                assert_eq!(undo_label.as_deref(), Some("Отменить применение"));
                assert!(apply_label.is_none());
                assert!(apply_job_id.is_none());
            }
            other => panic!("expected Russian updated notification, got {other:?}"),
        }
        match completion_notify(&job, true, "ru", CompletionOutcome::GeneratedOnly) {
            Some(WallpaperActionKind::Notify {
                title,
                image_path,
                undo_label,
                apply_label,
                apply_job_id,
                ..
            }) => {
                assert_eq!(title, "Изображение готово");
                assert!(image_path.is_some());
                assert!(undo_label.is_none());
                assert_eq!(apply_label.as_deref(), Some("Установить обои"));
                assert_eq!(apply_job_id.as_deref(), Some("job-1"));
            }
            other => panic!("expected Russian generated notification, got {other:?}"),
        }
        match completion_notify(&job, true, "ru", CompletionOutcome::AppliedLockOnly) {
            Some(WallpaperActionKind::Notify {
                title,
                undo_label,
                apply_label,
                apply_job_id,
                ..
            }) => {
                assert_eq!(title, "Экран блокировки обновлён");
                assert!(undo_label.is_none());
                assert_eq!(apply_label.as_deref(), Some("Установить обои"));
                assert_eq!(apply_job_id.as_deref(), Some("job-1"));
            }
            other => panic!("expected Russian lock screen notification, got {other:?}"),
        }
        match completion_notify(&job, true, "en", CompletionOutcome::GeneratedOnly) {
            Some(WallpaperActionKind::Notify {
                title,
                undo_label,
                apply_label,
                apply_job_id,
                ..
            }) => {
                assert_eq!(title, "Image generated");
                assert!(undo_label.is_none());
                assert_eq!(apply_label.as_deref(), Some("Set wallpaper"));
                assert_eq!(apply_job_id.as_deref(), Some("job-1"));
            }
            other => panic!("expected English generated notification, got {other:?}"),
        }
        match completion_notify(&job, true, "en", CompletionOutcome::AppliedLockOnly) {
            Some(WallpaperActionKind::Notify {
                title,
                undo_label,
                apply_label,
                apply_job_id,
                ..
            }) => {
                assert_eq!(title, "Lock screen updated");
                assert!(undo_label.is_none());
                assert_eq!(apply_label.as_deref(), Some("Set wallpaper"));
                assert_eq!(apply_job_id.as_deref(), Some("job-1"));
            }
            other => panic!("expected English lock screen notification, got {other:?}"),
        }

        // "auto" follows the Windows display language resolution.
        let expected_title = match resolve_notification_lang("auto") {
            NotificationLang::Ru => "Обои обновлены",
            NotificationLang::En => "Wallpaper updated",
        };
        match completion_notify(&job, true, "auto", CompletionOutcome::AppliedDesktop) {
            Some(WallpaperActionKind::Notify { title, .. }) => assert_eq!(title, expected_title),
            other => panic!("expected auto-language notification, got {other:?}"),
        }
    }

    #[test]
    fn notification_language_code_resolves_ru_en_and_auto() {
        assert_eq!(notification_language_code("ru"), "ru");
        assert_eq!(notification_language_code(" RU "), "ru");
        assert_eq!(notification_language_code("en"), "en");
        assert_eq!(notification_language_code(" En "), "en");
        let expected_auto = match resolve_notification_lang("auto") {
            NotificationLang::Ru => "ru",
            NotificationLang::En => "en",
        };
        assert_eq!(notification_language_code("auto"), expected_auto);
        assert_eq!(notification_language_code(""), expected_auto);
        assert!(matches!(notification_language_code("de"), "ru" | "en"));
    }

    #[test]
    fn completion_notify_truncates_long_prompts_and_tolerates_missing_preview() {
        let long = "я".repeat(250);
        let mut job = notify_test_job(&long, "tray", false);
        job.image_path = None;
        match completion_notify(&job, true, "ru", CompletionOutcome::GeneratedOnly) {
            Some(WallpaperActionKind::Notify {
                title,
                body,
                image_path,
                undo_label,
                apply_label,
                apply_job_id,
            }) => {
                assert_eq!(title, "Изображение готово");
                assert_eq!(body.chars().count(), 100);
                assert!(body.ends_with('…'));
                assert!(image_path.is_none());
                assert!(undo_label.is_none());
                assert_eq!(apply_label.as_deref(), Some("Установить обои"));
                assert_eq!(apply_job_id.as_deref(), Some("job-1"));
            }
            other => panic!("expected truncated notification, got {other:?}"),
        }
    }
}
