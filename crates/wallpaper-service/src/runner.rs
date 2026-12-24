//! Job runner: owns the inference worker child process and executes queued
//! generation jobs one at a time, reporting progress into the shared state.

use crate::state::{new_id, short_id, AppState};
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
/// Safety reserves used by the pre-flight memory checks.
const RAM_MARGIN_MB: u64 = 256;
const VRAM_MARGIN_MB: u64 = 256;
/// How long the service waits for the worker to confirm a model unload in the
/// idle runner loop before terminating the worker to free the memory.
const UNLOAD_ACK_TIMEOUT: Duration = Duration::from_secs(5);
/// Shorter unload wait while a running job is being interrupted (window close):
/// cancel first, then release the model or kill the worker.
const UNLOAD_ACK_TIMEOUT_ACTIVE: Duration = Duration::from_secs(3);
/// How long an active job gets to stop after Cancel before the worker is
/// asked to unload / is terminated.
const CANCEL_STOP_TIMEOUT: Duration = Duration::from_secs(3);

pub enum JobCommand {
    Run,
    Cancel { job_id: String },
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
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .kill_on_drop(true);
            cmd.env("WALLPAPER_AI_LOG", "info");
            let mut child = cmd.spawn().map_err(|e| format!("spawn worker: {e}"))?;
            let stdin = child.stdin.take().ok_or_else(|| "worker stdin unavailable".to_string())?;
            let stdout = child.stdout.take().ok_or_else(|| "worker stdout unavailable".to_string())?;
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
    const PATTERNS: [&str; 7] = [
        "out of memory",
        "outofmemory",
        "bad_alloc",
        "failed to allocate",
        "unable to allocate",
        "not enough memory",
        "insufficient memory",
    ];
    if PATTERNS.iter().any(|p| m.contains(p)) {
        return true;
    }
    // Some GPU backends only report a generic allocation failure naming the
    // device/backend.
    m.contains("alloc")
        && (m.contains("gpu") || m.contains("vulkan") || m.contains("cuda") || m.contains("device"))
}

/// Result of the GPU pre-flight checks for one job attempt.
struct GpuPreflight {
    vram_limit_mb: Option<u32>,
    vram_note: String,
}

/// Query free VRAM of the selected GPU device before loading the model.
/// Returns `Err(reason)` when the GPU cannot be used for this job; the caller
/// then switches the job to the CPU backend instead of failing it.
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
    quiet: bool,
) -> Result<GpuPreflight, String> {
    let devices = state
        .probe_engine_fresh_in(engine_dir, backend_key, presence.session_id)
        .map_err(|e| format!("Cannot query {backend_key} GPU devices: {e}"))?;
    // Ignore the CPU entry a GPU engine build also lists: a device whose
    // `backend` is not the selected GPU backend must never pass the VRAM
    // check (in session 0 it reported host RAM as "free VRAM").
    let gpu_devices: Vec<_> = devices
        .iter()
        .filter(|d| d.backend.eq_ignore_ascii_case(backend_key))
        .cloned()
        .collect();
    if gpu_devices.is_empty() {
        let seen = if devices.is_empty() {
            "no devices".to_string()
        } else {
            devices
                .iter()
                .map(|d| format!("{} [{}]", d.name, d.backend))
                .collect::<Vec<_>>()
                .join(", ")
        };
        return Err(format!(
            "No {backend_key} GPU device is available in the session where the worker runs (engine exposes: {seen})"
        ));
    }
    let dev = if device.is_empty() {
        gpu_devices.iter().find(|d| d.total_bytes > 0).cloned()
    } else {
        gpu_devices
            .iter()
            .find(|d| d.name.eq_ignore_ascii_case(device) || d.id.eq_ignore_ascii_case(device))
            .cloned()
    };
    let mut out = GpuPreflight {
        vram_limit_mb: None,
        vram_note: String::new(),
    };
    if let Some(d) = dev.filter(|d| d.total_bytes > 0) {
        let free_mb = d.free_bytes / (1024 * 1024);
        let total_mb = d.total_bytes / (1024 * 1024);
        if let Some(msg) = vram_shortage_message(&d.name, free_mb, total_mb) {
            return Err(msg);
        }
        let estimate_mb = job.params.estimated_total_memory_mb(model.size_bytes, true);
        if free_mb < estimate_mb {
            tracing::info!(
                "Job {}: {} MB free VRAM on {} is below the conservative {} MB estimate for {}x{}; relying on engine auto-fit and the VAE tiling retry",
                job.id, free_mb, d.name, estimate_mb, job.params.width, job.params.height
            );
        }
        out.vram_note = format!("{free_mb}/{total_mb} MB free VRAM");
        if quiet && settings.quiet_gpu_limit_mb > 0 {
            let cap = (settings.quiet_gpu_limit_mb as u64)
                .min(free_mb.saturating_sub(VRAM_MARGIN_MB)) as u32;
            if cap > 0 {
                out.vram_limit_mb = Some(cap);
            }
        }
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
                let stop = run_job(&state, worker.as_mut().unwrap(), &mut rx, job).await;
                let alive = worker.as_ref().map(|w| w.alive).unwrap_or(false);
                if !alive {
                    if let Some(mut w) = worker.take() {
                        w.kill().await;
                    }
                    restarts += 1;
                    set_worker_status(&state, |s| {
                        s.alive = false;
                        s.pid = None;
                        s.session_id = None;
                        s.stage = "restarting".into();
                        s.restarts = restarts;
                    });
                    tracing::warn!(
                        "Inference worker stopped unexpectedly; restarting in {} ms (restart #{restarts})",
                        backoff_ms
                    );
                    tokio::select! {
                        _ = tokio::time::sleep(Duration::from_millis(backoff_ms)) => {},
                        _ = async {
                            // Still honour shutdown during the backoff delay.
                            loop {
                                tokio::time::sleep(Duration::from_millis(100)).await;
                                if state.inner.lock().unwrap().shutdown { break; }
                            }
                        } => {}
                    }
                    // Respawn eagerly so the worker is ready for the next job.
                    match WorkerProc::spawn(&state).await {
                        Ok(w) => {
                            set_worker_status(&state, |s| {
                                s.alive = true;
                                s.pid = Some(w.pid);
                                s.session_id = w.session;
                                s.stage = "idle".into();
                                s.last_error = None;
                            });
                            worker = Some(w);
                            backoff_ms = 1500;
                        }
                        Err(e) => {
                            tracing::warn!("Worker restart failed: {e}; will retry on next job");
                            set_worker_status(&state, |s| s.last_error = Some(e));
                            backoff_ms = (backoff_ms * 2).min(30_000);
                        }
                    }
                } else {
                    backoff_ms = 1500;
                }
                if stop {
                    return;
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

/// Pre-flight free-VRAM guard.
///
/// The engine plans GPU memory itself (`auto_fit` managed weights plus a
/// spatial VAE tiling retry on allocation failure). A pixels-based estimate
/// must not reject the job before the engine tries: on an 8 GB card it counted
/// the model weights twice once the worker had them resident and refused valid
/// 1920x1080 Vulkan jobs. Only a device with practically no free VRAM is
/// rejected here.
fn vram_shortage_message(device: &str, free_mb: u64, total_mb: u64) -> Option<String> {
    if free_mb >= VRAM_MARGIN_MB {
        return None;
    }
    Some(format!(
        "Not enough free GPU memory: {device} reports only {free_mb} MB free of {total_mb} MB, and a {VRAM_MARGIN_MB} MB reserve is required before starting the engine"
    ))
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

/// Execute one job on the worker. Returns true when the service should stop.
async fn run_job(
    state: &Arc<AppState>,
    worker: &mut WorkerProc,
    rx: &mut mpsc::UnboundedReceiver<JobCommand>,
    mut job: Job,
) -> bool {
    let started = Instant::now();
    let settings = state.settings_snapshot();
    let model = match state.resolve_model(&settings, Some(&job.params.model_id)) {
        Some(m) => m,
        None => {
            fail_job(state, job, "The selected model file is missing".into());
            return false;
        }
    };
    let backend_override = job.params.backend.as_deref();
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
    if job.params.is_background() && settings.pause_on_battery && sysinfo::is_on_battery() {
        fail_job(
            state,
            job,
            "Not started: the machine is running on battery power and 'Pause schedules on battery' is enabled in Settings".into(),
        );
        return false;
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
    if backend_key == "cpu" {
        match state.resolve_device(&settings, job.params.device.as_deref(), "cpu") {
            Ok(d) => device = d,
            Err(e) => {
                fail_job(state, job, e);
                return false;
            }
        }
    } else {
        match state.resolve_device(&settings, job.params.device.as_deref(), &backend_key) {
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
    let mut cpu_retry_available = backend_key != "cpu";

    'attempt: loop {
        // Pre-flight may switch a GPU job to the CPU backend: low/free VRAM,
        // an unavailable GPU device or a failed device probe all fall back to
        // the installed CPU engine instead of failing the job outright.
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
                return false;
            }
            tracing::warn!(
                "Job {}: {reason} -> switching generation to the CPU backend",
                job.id
            );
            backend_key = "cpu".to_string();
            engine_dir = cpu_dir;
            device.clear();
            // History records the actual backend/device; drop the GPU device
            // so a fallback completion is not labelled with a GPU device.
            job.params.device = None;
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
            return false;
        }
        // GPU memory: query the free VRAM of the selected device before
        // loading. Any GPU problem switches to the CPU backend on the next
        // iteration instead of failing the job.
        let mut vram_limit_mb: Option<u32> = None;
        let mut vram_note = String::new();
        if backend_key != "cpu" {
            match check_gpu_preflight(
                state,
                &settings,
                &job,
                &model,
                &presence,
                &backend_key,
                &engine_dir,
                &device,
                quiet,
            ) {
                Ok(gpu) => {
                    vram_limit_mb = gpu.vram_limit_mb;
                    vram_note = gpu.vram_note;
                }
                Err(reason) => {
                    preflight_fallback = Some(reason);
                    continue 'attempt;
                }
            }
        }
        let on_gpu = backend_key != "cpu";

        // Host memory check for the backend actually chosen for this attempt.
        let (_total_ram_mb, avail_ram_mb) = sysinfo::quick_memory_mb();
        let ram_need_mb = job.params.estimated_runtime_memory_mb(on_gpu) + RAM_MARGIN_MB;
        if avail_ram_mb > 0 && avail_ram_mb < ram_need_mb {
            let msg = format!(
                "Not enough free memory to start: {avail_ram_mb} MB RAM available, but about {ram_need_mb} MB is required for {}x{} on the {backend_key} backend (includes a {RAM_MARGIN_MB} MB reserve). Close memory-heavy applications or lower the resolution.",
                job.params.width, job.params.height
            );
            fail_job(state, job, msg);
            return false;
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
        "vae_path": if settings.vae_path.trim().is_empty() { None } else { Some(settings.vae_path.trim().to_string()) },
        "output_path": output_path.to_string_lossy(),
    });
    if let Err(e) = worker.send(&req).await {
        mark_interrupted(state, &mut job, format!("Could not send the job to the inference worker: {e}"));
        return false;
    }

    let mut cancel_requested = false;
    loop {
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
                    Some(WorkerEvent::Loading { backend, .. }) => {
                        set_worker_status(state, |s| {
                            s.stage = "loading".into();
                            s.loaded_model = Some(model.file_name.clone());
                            s.engine_dir = Some(engine_dir.to_string_lossy().to_string());
                        });
                        tracing::info!(
                            "Job {}: worker loading model on backend '{}'",
                            job.id,
                            backend
                        );
                        update_progress(state, &job.id, "loading", 0, 0, started);
                    }
                    Some(WorkerEvent::Progress { job_id, stage, step, total }) => {
                        if job_id == job.id {
                            let st = if stage == "sampling" || stage == "loading" { stage.as_str() } else { "sampling" };
                            update_progress(state, &job.id, st, step.max(0) as u32, total.max(0) as u32, started);
                            set_worker_status(state, |s| s.stage = st.to_string());
                        }
                    }
                    Some(WorkerEvent::Done { job_id, output_path: out, width, height, seed, model_name, backend, duration_ms }) => {
                        if job_id != job.id { continue; }
                        complete_job(state, &settings, &mut job, &out, width, height, seed, &model_name, &backend, duration_ms);
                        set_worker_status(state, |s| {
                            s.stage = "idle".into();
                            s.loaded_model = Some(model.file_name.clone());
                            s.engine_dir = Some(engine_dir.to_string_lossy().to_string());
                        });
                        return false;
                    }
                    Some(WorkerEvent::Error { job_id, message, cancelled }) => {
                        if job_id != job.id && !job_id.is_empty() { continue; }
                        let was_cancelled = cancelled || cancel_requested;
                        if !was_cancelled && backend_key != "cpu" && cpu_retry_available && is_gpu_memory_error(&message) {
                            // GPU load/generation ran out of memory: unload the
                            // GPU engine and retry the same job once on the CPU
                            // backend (never more than once).
                            cpu_retry_available = false;
                            tracing::warn!(
                                "Job {}: GPU backend '{backend_key}' failed with a memory allocation error ({message}); unloading the GPU model and retrying on the CPU backend",
                                job.id
                            );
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
                                mark_interrupted(state, &mut job, "Inference worker exited after a GPU out-of-memory error; the job was marked interrupted".into());
                                return false;
                            }
                            let cpu_dir = state.app_home.join("engines").join("cpu");
                            let cpu_dll = cpu_dir.join("stable-diffusion.dll");
                            if !cpu_dll.is_file() {
                                let msg = format!(
                                    "{message} The CPU fallback backend is unavailable: the CPU inference engine is not installed ({} is missing).",
                                    cpu_dll.display()
                                );
                                finish_with_error(state, job, msg, false, started);
                                set_worker_status(state, |s| {
                                    s.stage = "idle".into();
                                    s.last_error = Some("see job error".into());
                                });
                                return false;
                            }
                            backend_key = "cpu".to_string();
                            engine_dir = cpu_dir;
                            device.clear();
                            job.params.device = None;
                            preflight_fallback = None;
                            tracing::warn!("Job {}: retrying generation on the CPU backend", job.id);
                            continue 'attempt;
                        }
                        finish_with_error(state, job, message, was_cancelled, started);
                        set_worker_status(state, |s| { s.stage = "idle".into(); s.last_error = Some("see job error".into()); });
                        return false;
                    }
                    Some(WorkerEvent::Bye) | None => {
                        // Also flag the local handle so the runner takes the
                        // restart branch immediately instead of dispatching the
                        // next queued job to a dead worker.
                        worker.alive = false;
                        mark_interrupted(state, &mut job, "Inference worker exited unexpectedly (crash or out of memory). The job was marked interrupted; use Retry to run it again.".into());
                        return false;
                    }
                    Some(_) => {}
                }
            }
            cmd = rx.recv() => {
                match cmd {
                    Some(JobCommand::Cancel { job_id }) => {
                        if job_id == job.id || job_id.is_empty() {
                            if !cancel_requested {
                                cancel_requested = true;
                                let _ = worker.send(&json!({"type":"Cancel","job_id":job.id})).await;
                                update_progress(state, &job.id, "cancelling", 0, 0, started);
                            }
                        }
                        // Cancelling a different, still-queued job is handled by
                        // the server/state layer.
                    }
                    Some(JobCommand::Shutdown) => {
                        state.inner.lock().unwrap().shutdown = true;
                        let _ = worker.send(&json!({"type":"Cancel","job_id":job.id})).await;
                        // Wait briefly for the worker to acknowledge cancellation.
                        let _ = tokio::time::timeout(Duration::from_secs(3), worker.events.recv()).await;
                        mark_interrupted(state, &mut job, "Service stopped while the job was running".into());
                        return true;
                    }
                    Some(JobCommand::RestartWorker) => {
                        worker.kill().await;
                        mark_interrupted(state, &mut job, "Inference worker was restarted while the job was running".into());
                        return false;
                    }
                    Some(JobCommand::ReleaseMemory) => {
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
                        return false;
                    }
                    Some(JobCommand::Probe { respond, .. }) => {
                        let _ = respond.send(Err("The inference worker is busy generating an image".into()));
                    }
                    Some(JobCommand::Run) => {}
                    None => {
                        worker.kill().await;
                        mark_interrupted(state, &mut job, "Service shutting down".into());
                        return true;
                    }
                }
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
    job.elapsed_ms = started.elapsed().as_millis() as u64;
    let _ = state.db.upsert_job(&job);
    let mut inner = state.inner.lock().unwrap();
    inner.active = None;
    inner.last_completed = Some(job);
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
        device: job.params.device.clone().unwrap_or_default(),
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
    if should_apply {
        let fallback_target = state.settings_snapshot().wallpaper_target;
        let target = resolve_wallpaper_target(
            if job.params.wallpaper_target.trim().is_empty() {
                None
            } else {
                Some(job.params.wallpaper_target.as_str())
            },
            &fallback_target,
        );
        let path = output_path.to_string();
        if target.applies_desktop() {
            state.push_action(WallpaperActionKind::Apply {
                path: path.clone(),
                monitor_id: settings.wallpaper_monitor.clone(),
                fit: settings.wallpaper_fit.clone(),
            });
        }
        if target.applies_lock() {
            state.push_action(WallpaperActionKind::ApplyLockScreen { path });
        }
        tracing::info!("Applied job {} wallpaper to target '{}'", job.id, target.as_str());
    }
    if let Some(notify) = completion_notify(job, settings.notifications_enabled, should_apply) {
        state.push_action(notify);
    }
}

/// Desktop notification raised when a job finishes. Only quiet/background jobs
/// notify; ordinary foreground generation in the open GUI window stays silent.
/// The quiet job's live progress popup in the agent is driven separately by the
/// service's poll response.
fn completion_notify(
    job: &Job,
    notifications_enabled: bool,
    should_apply: bool,
) -> Option<WallpaperActionKind> {
    if !notifications_enabled || !job.params.is_background() {
        return None;
    }
    if should_apply {
        Some(WallpaperActionKind::Notify {
            title: "Wallpaper AI".into(),
            body: format!(
                "Wallpaper updated: {}",
                job.params.prompt.chars().take(80).collect::<String>()
            ),
        })
    } else {
        Some(WallpaperActionKind::Notify {
            title: "Wallpaper AI".into(),
            body: "Image generated".into(),
        })
    }
}

/// Shared helper used by the scheduler loops to build a job's params.
pub fn schedule_params(schedule: &Schedule, settings: &Settings, prompt: String) -> GenerationParams {
    let p = &schedule.params;
    // `None` = follow the global defaults and inherit the LoRAs bound to the
    // model; `Some(list)` = explicit per-schedule override (an empty list
    // disables LoRAs for this schedule entirely).
    let (loras, use_model_loras) = match &p.loras {
        Some(list) => (list.clone(), false),
        None => (settings.default_loras.clone(), true),
    };
    GenerationParams {
        prompt,
        negative_prompt: if schedule.negative_prompt.trim().is_empty() {
            settings.negative_prompt.clone()
        } else {
            schedule.negative_prompt.clone()
        },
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
        quiet: p.quiet || settings.quiet_mode || matches!(schedule.mode.as_str(), "random" | "interval"),
        auto_apply: p.apply_wallpaper || settings.apply_after_scheduled,
        wallpaper_target: resolve_wallpaper_target(
            p.wallpaper_target.as_deref(),
            &settings.wallpaper_target,
        )
        .as_str()
        .to_string(),
        source: format!("schedule:{}", schedule.id),
        schedule_id: Some(schedule.id.clone()),
        loras,
        use_model_loras,
        fit_to_desktop: settings.auto_fit_desktop,
        allow_upscale: settings.upscale_to_desktop,
        target_width: 0,
        target_height: 0,
    }
}

/// Called by the scheduler loop when a schedule is due.
pub fn fire_schedule(state: &Arc<AppState>, schedule: &Schedule, rng: &mut impl rand::Rng) {
    let settings = state.settings_snapshot();
    let prompt = sched::schedule_prompt(schedule, &settings.hemisphere, rng);
    let params = schedule_params(schedule, &settings, prompt);
    match state.enqueue_job(params, 1) {
        Ok(job) => tracing::info!("Schedule '{}' queued job {}", schedule.name, job.id),
        Err(e) => tracing::warn!("Schedule '{}' could not enqueue a job: {e}", schedule.name),
    }
}

#[allow(dead_code)]
pub fn unused_request_marker(_: WorkerRequest) {}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn vram_precheck_allows_1080p_with_resident_model() {
        // Regression: 1920x1080 on an 8 GB Vulkan card while the worker has
        // the model resident reports ~4 GB free. The engine fits the job with
        // auto-fit and VAE tiling, so the pre-flight must not reject it.
        assert!(vram_shortage_message("Vulkan0", 4072, 8188).is_none());
        assert!(vram_shortage_message("Vulkan0", 7259, 8171).is_none());
        // A device with essentially no free VRAM still fails with a clear
        // message before the engine is asked to allocate anything.
        let msg = vram_shortage_message("Vulkan0", 128, 8188).expect("must reject");
        assert!(msg.contains("128 MB free"));
        assert!(msg.contains("256 MB reserve"));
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
        let p = schedule_params(&sched, &settings, "hello".into());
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
        let p = schedule_params(&sched, &settings, "override".into());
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
        let p2 = schedule_params(&sample_schedule(disabled_loras), &settings, "x".into());
        assert!(p2.loras.is_empty());

        let mut empty_backend = params.clone();
        empty_backend.backend = Some("  ".into());
        let p3 = schedule_params(&sample_schedule(empty_backend), &settings, "x".into());
        assert!(p3.backend.is_none());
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
            image_path: None,
            history_id: None,
            attempts: 1,
            stage: "completed".into(),
            progress_step: 0,
            progress_total: 0,
            elapsed_ms: 0,
            worker_pid: None,
        }
    }

    #[test]
    fn completion_notify_is_gated_to_quiet_and_background_jobs() {
        // Foreground manual GUI generation never raises a desktop notification.
        let manual = notify_test_job("a cat", "manual", false);
        assert!(completion_notify(&manual, true, true).is_none());
        assert!(completion_notify(&manual, true, false).is_none());

        // Quiet/background jobs notify when the setting is enabled.
        for (source, quiet) in [("manual", true), ("tray", false), ("schedule:s1", false), ("idle", false), ("lock", false)] {
            let job = notify_test_job("a cat", source, quiet);
            match completion_notify(&job, true, true) {
                Some(WallpaperActionKind::Notify { body, .. }) => {
                    assert!(body.starts_with("Wallpaper updated: a cat"), "{body}");
                }
                other => panic!("expected updated notification for {source}/{quiet}, got {other:?}"),
            }
            match completion_notify(&job, true, false) {
                Some(WallpaperActionKind::Notify { body, .. }) => assert_eq!(body, "Image generated"),
                other => panic!("expected generated notification for {source}/{quiet}, got {other:?}"),
            }
            assert!(completion_notify(&job, false, true).is_none());
        }
    }
}
