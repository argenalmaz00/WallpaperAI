//! Named pipe server and request dispatch.

use crate::runner::JobCommand;
use crate::state::{new_id, AppState};
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::windows::named_pipe::NamedPipeServer;
use tokio::sync::oneshot;
use wallpaper_core::*;
use wallpaper_ipc::{create_server_pipe, read_request, request_timeout, write_response, Request, Response};

const ERROR_ACCESS_DENIED: i32 = 5;
const ERROR_PIPE_BUSY: i32 = 231;
const PIPE_RETRY_INITIAL: Duration = Duration::from_millis(500);
const PIPE_RETRY_MAX: Duration = Duration::from_secs(30);
const PIPE_ERROR_LOG_INTERVAL: Duration = Duration::from_secs(300);
const DUPLICATE_PING_TIMEOUT: Duration = Duration::from_millis(1500);

/// Result of binding the first (owning) control pipe instance during startup.
pub enum InitialPipe {
    Bound(NamedPipeServer),
    Duplicate,
    Stopped,
}

struct RetryState {
    attempts: u32,
    delay: Duration,
    last_log: Option<(Instant, Option<i32>)>,
    suppressed: u32,
}

impl RetryState {
    fn new() -> Self {
        Self {
            attempts: 0,
            delay: PIPE_RETRY_INITIAL,
            last_log: None,
            suppressed: 0,
        }
    }

    fn on_error(&mut self, err: &io::Error, what: &str) -> Duration {
        self.attempts = self.attempts.saturating_add(1);
        let code = err.raw_os_error();
        let due = match self.last_log {
            None => true,
            Some((at, last_code)) => last_code != code || at.elapsed() >= PIPE_ERROR_LOG_INTERVAL,
        };
        if due {
            if self.suppressed > 0 {
                tracing::error!(
                    "{what}: {err} (attempt {}, {} similar errors suppressed)",
                    self.attempts,
                    self.suppressed
                );
            } else if self.attempts == 1 {
                tracing::error!("{what}: {err}; retrying with backoff");
            } else {
                tracing::error!("{what}: {err} (attempt {})", self.attempts);
            }
            self.last_log = Some((Instant::now(), code));
            self.suppressed = 0;
        } else {
            self.suppressed = self.suppressed.saturating_add(1);
        }
        let delay = self.delay;
        self.delay = (self.delay * 2).min(PIPE_RETRY_MAX);
        delay
    }

    fn reset(&mut self, what: &str) {
        if self.attempts > 0 {
            tracing::info!("{what} after {} failed attempt(s)", self.attempts);
        }
        *self = Self::new();
    }
}

fn is_pipe_conflict(err: &io::Error) -> bool {
    matches!(err.raw_os_error(), Some(ERROR_ACCESS_DENIED) | Some(ERROR_PIPE_BUSY))
}

async fn control_pipe_is_live() -> bool {
    request_timeout(&Request::Ping, DUPLICATE_PING_TIMEOUT).await.is_ok()
}

async fn sleep_or_stop(delay: Duration, stop: &AtomicBool) -> bool {
    let deadline = Instant::now() + delay;
    loop {
        if stop.load(Ordering::SeqCst) {
            return true;
        }
        let now = Instant::now();
        if now >= deadline {
            return false;
        }
        tokio::time::sleep((deadline - now).min(Duration::from_millis(100))).await;
    }
}

/// Creates the first pipe instance. If another WallpaperAIService already
/// answers on the control pipe, reports `Duplicate` so this process can exit
/// instead of running a second scheduler/runner or spamming errors. Other
/// failures retry with exponential backoff and rate-limited logging.
pub async fn bind_initial_pipe(stop: &AtomicBool) -> InitialPipe {
    let mut retry = RetryState::new();
    loop {
        if stop.load(Ordering::SeqCst) {
            return InitialPipe::Stopped;
        }
        match create_server_pipe(true) {
            Ok(server) => {
                retry.reset("Control pipe created");
                return InitialPipe::Bound(server);
            }
            Err(e) => {
                // FILE_FLAG_FIRST_PIPE_INSTANCE reports ERROR_ACCESS_DENIED
                // when the pipe name is already owned by another process.
                if is_pipe_conflict(&e) && control_pipe_is_live().await {
                    tracing::warn!(
                        "Control pipe is already served by another WallpaperAIService instance; this duplicate process will exit"
                    );
                    return InitialPipe::Duplicate;
                }
                let delay = retry.on_error(&e, "Failed to create control pipe");
                if sleep_or_stop(delay, stop).await {
                    return InitialPipe::Stopped;
                }
            }
        }
    }
}

pub async fn run_pipe_server(state: Arc<AppState>, initial: NamedPipeServer) {
    let mut next = Some(initial);
    let mut create_retry = RetryState::new();
    let mut connect_retry = RetryState::new();
    loop {
        let mut server = match next.take() {
            Some(s) => s,
            None => match create_server_pipe(false) {
                Ok(s) => {
                    create_retry.reset("Control pipe recreated");
                    s
                }
                Err(e) => {
                    let delay = create_retry.on_error(&e, "Failed to create control pipe");
                    tokio::time::sleep(delay).await;
                    continue;
                }
            },
        };
        if let Err(e) = server.connect().await {
            let delay = connect_retry.on_error(&e, "Control pipe connect failed");
            tokio::time::sleep(delay).await;
            continue;
        }
        connect_retry.reset("Control pipe connected");
        let st = state.clone();
        tokio::spawn(async move {
            handle_connection(st, server).await;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipe_conflict_classification() {
        assert!(is_pipe_conflict(&io::Error::from_raw_os_error(ERROR_ACCESS_DENIED)));
        assert!(is_pipe_conflict(&io::Error::from_raw_os_error(ERROR_PIPE_BUSY)));
        assert!(!is_pipe_conflict(&io::Error::from_raw_os_error(2)));
    }

    fn save_test_schedule(enabled: bool) -> Schedule {
        Schedule {
            id: "sched-1".into(),
            name: "Morning".into(),
            mode: "daily".into(),
            enabled,
            prompt: "sunrise".into(),
            negative_prompt: String::new(),
            params: ScheduleParams {
                time: "09:30".into(),
                ..Default::default()
            },
            next_run_at: None,
            last_run_at: None,
            created_at: String::new(),
        }
    }

    fn local_naive(rfc3339: &str) -> chrono::NaiveDateTime {
        chrono::DateTime::parse_from_rfc3339(rfc3339)
            .unwrap()
            .naive_local()
    }

    #[test]
    fn create_enabled_schedule_computes_next_run() {
        let now = chrono::NaiveDate::from_ymd_opt(2026, 3, 10)
            .unwrap()
            .and_hms_opt(8, 0, 0)
            .unwrap();
        let mut incoming = save_test_schedule(true);
        incoming.id.clear();
        let created = resolve_schedule_for_save(incoming, None, now, "2026-03-10T08:00:00+00:00");
        assert!(!created.id.is_empty());
        assert_eq!(created.created_at, "2026-03-10T08:00:00+00:00");
        assert!(created.last_run_at.is_none());
        let next = created.next_run_at.unwrap();
        assert_eq!(
            local_naive(&next),
            chrono::NaiveDate::from_ymd_opt(2026, 3, 10)
                .unwrap()
                .and_hms_opt(9, 30, 0)
                .unwrap()
        );
    }

    #[test]
    fn create_disabled_schedule_has_no_next_run() {
        let now = chrono::NaiveDate::from_ymd_opt(2026, 3, 10)
            .unwrap()
            .and_hms_opt(8, 0, 0)
            .unwrap();
        let created = resolve_schedule_for_save(save_test_schedule(false), None, now, "now");
        assert!(created.next_run_at.is_none());
    }

    #[test]
    fn editing_enabled_schedule_preserves_existing_next_run_and_audit_fields() {
        let now = chrono::NaiveDate::from_ymd_opt(2026, 3, 10)
            .unwrap()
            .and_hms_opt(8, 0, 0)
            .unwrap();
        let existing = Schedule {
            enabled: true,
            next_run_at: Some("2026-03-12T09:30:00+00:00".into()),
            last_run_at: Some("2026-03-09T09:30:00+00:00".into()),
            created_at: "2026-03-01T00:00:00+00:00".into(),
            ..save_test_schedule(true)
        };
        // Payload has a changed time and a stale/missing next run (e.g. old UI).
        let mut incoming = save_test_schedule(true);
        incoming.params.time = "21:00".into();
        incoming.next_run_at = None;
        incoming.last_run_at = None;
        incoming.created_at = "1999-01-01T00:00:00+00:00".into();
        let saved = resolve_schedule_for_save(incoming, Some(&existing), now, "2026-03-10T08:00:00+00:00");
        assert_eq!(saved.next_run_at.as_deref(), Some("2026-03-12T09:30:00+00:00"));
        assert_eq!(saved.last_run_at.as_deref(), Some("2026-03-09T09:30:00+00:00"));
        assert_eq!(saved.created_at, "2026-03-01T00:00:00+00:00");
        assert_eq!(saved.params.time, "21:00");
    }

    #[test]
    fn enabling_schedule_computes_fresh_next_run() {
        let now = chrono::NaiveDate::from_ymd_opt(2026, 3, 10)
            .unwrap()
            .and_hms_opt(8, 0, 0)
            .unwrap();
        let existing = Schedule {
            enabled: false,
            next_run_at: None,
            ..save_test_schedule(false)
        };
        let saved = resolve_schedule_for_save(save_test_schedule(true), Some(&existing), now, "now");
        let next = saved.next_run_at.expect("newly enabled schedule gets a next run");
        assert_eq!(
            local_naive(&next),
            chrono::NaiveDate::from_ymd_opt(2026, 3, 10)
                .unwrap()
                .and_hms_opt(9, 30, 0)
                .unwrap()
        );
    }

    #[test]
    fn enabled_schedule_with_missing_or_invalid_next_run_is_recomputed() {
        let now = chrono::NaiveDate::from_ymd_opt(2026, 3, 10)
            .unwrap()
            .and_hms_opt(8, 0, 0)
            .unwrap();
        for bad in [None, Some("not-a-date".to_string()), Some("".to_string())] {
            let existing = Schedule {
                enabled: true,
                next_run_at: bad,
                ..save_test_schedule(true)
            };
            let mut incoming = save_test_schedule(true);
            incoming.next_run_at = Some("2001-01-01T00:00:00+00:00".into());
            let saved = resolve_schedule_for_save(incoming, Some(&existing), now, "now");
            let next = saved.next_run_at.expect("missing/invalid next run is recomputed");
            assert_eq!(
                local_naive(&next),
                chrono::NaiveDate::from_ymd_opt(2026, 3, 10)
                    .unwrap()
                    .and_hms_opt(9, 30, 0)
                    .unwrap()
            );
        }
    }

    #[test]
    fn disabling_schedule_clears_next_run() {
        let now = chrono::NaiveDate::from_ymd_opt(2026, 3, 10)
            .unwrap()
            .and_hms_opt(8, 0, 0)
            .unwrap();
        let existing = Schedule {
            enabled: true,
            next_run_at: Some("2026-03-12T09:30:00+00:00".into()),
            ..save_test_schedule(true)
        };
        let mut incoming = save_test_schedule(false);
        incoming.next_run_at = Some("2026-03-12T09:30:00+00:00".into());
        let saved = resolve_schedule_for_save(incoming, Some(&existing), now, "now");
        assert!(saved.next_run_at.is_none());
    }

    #[test]
    fn retry_backs_off_caps_and_throttles_logs() {
        let mut retry = RetryState::new();
        let err = io::Error::from_raw_os_error(ERROR_ACCESS_DENIED);
        assert_eq!(retry.on_error(&err, "test"), Duration::from_millis(500));
        assert_eq!(retry.attempts, 1);
        assert_eq!(retry.suppressed, 0);
        let mut last = Duration::ZERO;
        for _ in 0..10 {
            last = retry.on_error(&err, "test");
        }
        assert_eq!(last, PIPE_RETRY_MAX);
        assert!(retry.attempts == 11);
        assert!(retry.suppressed > 0);
        retry.reset("recovered");
        assert_eq!(retry.attempts, 0);
        assert_eq!(retry.delay, PIPE_RETRY_INITIAL);
    }
}

async fn handle_connection(state: Arc<AppState>, mut server: tokio::net::windows::named_pipe::NamedPipeServer) {
    let req = match tokio::time::timeout(Duration::from_secs(15), read_request(&mut server)).await {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => {
            tracing::debug!("Control pipe request error: {e}");
            return;
        }
        Err(_) => {
            tracing::debug!("Control pipe request timed out");
            return;
        }
    };
    let resp = match req {
        // Ping is always answered immediately, even while the heavy startup
        // initialization is still running, so clients can distinguish a
        // loading service from an unavailable one.
        Request::Ping => Response::Pong {
            version: VERSION.to_string(),
        },
        // Every other request is rejected without blocking on heavy dispatch
        // until initialization has finished.
        _ if !state.is_ready() => Response::error("starting", "Service is starting"),
        other => match tokio::time::timeout(Duration::from_secs(900), dispatch(&state, other)).await {
            Ok(r) => r,
            Err(_) => Response::error("timeout", "The request took too long to process"),
        },
    };
    let _ = write_response(&mut server, &resp).await;
}

async fn dispatch(state: &Arc<AppState>, req: Request) -> Response {
    match req {
        Request::Ping => Response::Pong {
            version: VERSION.to_string(),
        },
        // Defense in depth if dispatch is ever reached directly: no request
        // other than Ping is served before startup initialization completes.
        _ if !state.is_ready() => Response::error("starting", "Service is starting"),
        Request::GetStatus => Response::Status {
            status: state.status(),
        },
        Request::GetSystemMetrics => {
            // Sampling CPU/RAM/battery can take hundreds of milliseconds; keep
            // it off the async workers so the pipe accept loop never starves
            // while several polling clients refresh at once.
            let state = state.clone();
            match tokio::task::spawn_blocking(move || state.sys.lock().unwrap().sample()).await {
                Ok(metrics) => Response::Metrics { metrics },
                Err(e) => Response::error("metrics", format!("System metrics failed: {e}")),
            }
        }
        Request::GetAppMetrics => {
            // PDH GPU counters + NVML init can block for several seconds on
            // first use; run the whole sample on the blocking pool.
            let state = state.clone();
            match tokio::task::spawn_blocking(move || {
                let worker_pid = state.inner.lock().unwrap().worker.pid;
                let backend = state.resolve_backend(&state.settings_snapshot(), None).0;
                state.app_metrics.lock().unwrap().sample(worker_pid, &backend)
            })
            .await
            {
                Ok(metrics) => Response::AppMetrics { metrics },
                Err(e) => Response::error("metrics", format!("App metrics failed: {e}")),
            }
        }
        Request::GetModels => {
            // Pick up model files dropped into the models folder outside the
            // Import flow before answering every catalog refresh.
            let scan_state = state.clone();
            let _ = tokio::task::spawn_blocking(move || scan_state.rescan_library()).await;
            Response::Models {
                models: state.db.list_models(),
                models_dir: state.models_dir().to_string_lossy().to_string(),
            }
        }
        Request::ImportModel { path, copy_to_library } => {
            import_model(state, &path, copy_to_library).await
        }
        Request::RemoveModel {
            model_id,
            delete_loras,
        } => match remove_model(state, &model_id, delete_loras) {
            Ok(()) => Response::Models {
                models: state.db.list_models(),
                models_dir: state.models_dir().to_string_lossy().to_string(),
            },
            Err(e) => Response::error("model", e),
        },
        Request::ProbeModel { model_id } => probe_model(state, &model_id).await,
        Request::GetDevices => {
            let home = state.app_home.clone();
            let state2 = state.clone();
            match tokio::task::spawn_blocking(move || {
                let mut devices = Vec::new();
                for key in ["cpu", "cuda", "vulkan"] {
                    let dir = home.join("engines").join(key);
                    if !dir.join("stable-diffusion.dll").is_file() {
                        continue;
                    }
                    match state2.probe_engine(&dir, key) {
                        Ok(list) => {
                            for d in list {
                                // Every GPU engine build also registers the CPU
                                // backend, so the same CPU device is reported by
                                // several engines; list it once.
                                if !devices.iter().any(|e: &wallpaper_core::DeviceInfo| e.id == d.id) {
                                    devices.push(d);
                                }
                            }
                        }
                        Err(e) => tracing::warn!("Device probe failed for {key}: {e}"),
                    }
                }
                devices
            })
            .await
            {
                Ok(devices) => Response::Devices { devices },
                Err(e) => Response::error("devices", format!("Device enumeration failed: {e}")),
            }
        }
        Request::GetSettings => Response::Settings {
            settings: state.settings_snapshot(),
        },
        Request::UpdateSettings { settings } => match state.update_settings(settings) {
            Ok(s) => Response::Settings { settings: s },
            Err(e) => Response::error("settings", e),
        },
        Request::GenerateImage { params, priority } => match state.enqueue_job(params, priority.unwrap_or(0)) {
            Ok(job) => Response::Job { job },
            Err(e) => Response::error("invalid_request", e),
        },
        Request::CancelGeneration { job_id } => {
            if state.cancel_job(&job_id) {
                Response::Ok
            } else {
                Response::error("not_found", "No queued or running job matches this id")
            }
        }
        Request::ContinueJob { job_id } => match state.continue_job(&job_id) {
            Ok(()) => Response::Ok,
            Err((code, message)) => Response::error(code, message),
        },
        Request::RetryJob { job_id } => match state.db.get_job(&job_id) {
            None => Response::error("not_found", "Job not found"),
            Some(job) => {
                if !job.status.is_terminal() {
                    return Response::error("conflict", "The job has not finished yet");
                }
                let mut params = job.params.clone();
                params.source = "retry".into();
                match state.enqueue_job(params, 0) {
                    Ok(new_job) => {
                        state.db.delete_job(&job_id);
                        Response::Job { job: new_job }
                    }
                    Err(e) => Response::error("invalid_request", e),
                }
            }
        },
        Request::RemoveJob { job_id } => {
            let running = state
                .inner
                .lock()
                .unwrap()
                .active
                .as_ref()
                .map(|a| a.id == job_id)
                .unwrap_or(false);
            if running {
                return Response::error("conflict", "Cancel the running job before removing it");
            }
            state.cancel_job(&job_id);
            state.db.delete_job(&job_id);
            Response::Ok
        }
        Request::GetJobs { limit } => Response::Jobs {
            jobs: state.list_jobs(limit.unwrap_or(100)),
        },
        Request::PauseScheduling { paused } => {
            state.inner.lock().unwrap().scheduler_paused = paused;
            tracing::info!("Scheduler {}", if paused { "paused" } else { "resumed" });
            Response::Ok
        }
        Request::GetHistory { query } => Response::History {
            items: state.db.list_history(&query),
        },
        Request::DeleteHistory { id, delete_file } => {
            match state.db.delete_history(&id) {
                Some(rec) => {
                    if delete_file {
                        let p = std::path::PathBuf::from(&rec.image_path);
                        if p.starts_with(state.images_dir()) {
                            let _ = std::fs::remove_file(&p);
                        }
                    }
                    Response::Ok
                }
                None => Response::error("not_found", "History entry not found"),
            }
        }
        Request::GetSchedules => Response::Schedules {
            schedules: state.db.list_schedules(),
        },
        Request::CreateSchedule { schedule } => save_schedule(state, schedule, true),
        Request::UpdateSchedule { schedule } => save_schedule(state, schedule, false),
        Request::DeleteSchedule { id } => {
            state.db.delete_schedule(&id);
            Response::Ok
        }
        Request::RunScheduleNow { id } => match state.db.get_schedule(&id) {
            Some(s) => {
                let mut rng = rand::thread_rng();
                match crate::runner::fire_schedule_manual(state, &s, &mut rng) {
                    Ok(()) => Response::Ok,
                    Err(e) => Response::error("schedule_failed", e.message()),
                }
            }
            None => Response::error("not_found", "Schedule not found"),
        },
        Request::ApplyWallpaper {
            path,
            fit,
            monitor_id,
            target,
        } => apply_wallpaper(state, &path, fit, monitor_id, target),
        Request::ApplyJobWallpaper { job_id } => apply_job_wallpaper(state, &job_id),
        Request::RestorePreviousWallpaper => {
            let (prev, fit) = {
                let inner = state.inner.lock().unwrap();
                (
                    inner.previous_wallpapers.clone(),
                    inner
                        .previous_fit
                        .clone()
                        .unwrap_or_else(|| state.settings_snapshot().wallpaper_fit.clone()),
                )
            };
            if prev.is_empty() {
                return Response::error(
                    "no_previous",
                    "No previous wallpaper has been recorded yet (the agent records it when it first applies a wallpaper)",
                );
            }
            if !state.inner.lock().unwrap().agent_online() {
                return Response::error("agent_offline", "The Wallpaper AI user agent is not running in the desktop session");
            }
            state.push_action(WallpaperActionKind::Restore { paths: prev, fit });
            Response::Ok
        }
        Request::GetMonitors => Response::Monitors {
            monitors: state.inner.lock().unwrap().monitors.clone(),
        },
        Request::GetLoras => loras_response(state),
        Request::ImportLora { path, copy_to_library } => {
            import_lora(state, &path, copy_to_library).await
        }
        Request::RemoveLora { lora_id } => match remove_lora(state, &lora_id) {
            Ok(()) => loras_response(state),
            Err(e) => Response::error("lora", e),
        },
        Request::SetModelLoras { model_id, loras } => set_model_loras(state, &model_id, &loras),
        Request::UpdateInstallGuard { lock } => Response::UpdateInstallGuard {
            guard: state.update_install_guard(lock),
        },
        Request::CancelUpdateInstall => {
            state.cancel_update_install();
            Response::Ok
        }
        Request::GetLogs { lines } => {
            // Reading/tailing the log file is synchronous disk I/O; do it on
            // the blocking pool so the pipe accept loop stays responsive.
            let state = state.clone();
            let lines = lines.unwrap_or(200).min(2000) as usize;
            match tokio::task::spawn_blocking(move || {
                let path = std::env::var("WALLPAPER_AI_LOG_FILE")
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|_| state.user_data.join("logs").join("service.log"));
                crate::logfile::tail(&path, lines)
            })
            .await
            {
                Ok(lines) => Response::Logs { lines },
                Err(e) => Response::error("logs", format!("Log read failed: {e}")),
            }
        }
        Request::RestartWorker => {
            let _ = state.job_tx.send(JobCommand::RestartWorker);
            Response::Ok
        }
        Request::ReleaseMemory => {
            let _ = state.job_tx.send(JobCommand::ReleaseMemory);
            Response::Ok
        }
        Request::AgentPoll { poll } => {
            let actions = state.agent_take_actions(&poll);
            let paused = state.inner.lock().unwrap().scheduler_paused;
            let notification_job = state.notification_job();
            let settings = state.settings_snapshot();
            Response::AgentActions {
                actions,
                scheduler_paused: paused,
                notification_job,
                notification_language: crate::runner::notification_language_code(&settings.language)
                    .to_string(),
            }
        }
    }
}

/// Resolve the persisted fields of a schedule being created or updated.
///
/// Editing an existing enabled schedule must not move its pending occurrence
/// (or disturb a job already running for it), so a valid stored
/// `next_run_at` is preserved as-is. A fresh next run is only computed when
/// it is genuinely required:
/// - the schedule is created enabled,
/// - it transitions from disabled to enabled,
/// - it is enabled but the stored `next_run_at` is missing or unparsable.
///
/// Disabling clears `next_run_at`. Stored identity/audit fields
/// (`id`, `created_at`, `last_run_at`) are authoritative on update so a stale
/// client payload cannot rewind them.
fn resolve_schedule_for_save(
    mut schedule: Schedule,
    existing: Option<&Schedule>,
    now: chrono::NaiveDateTime,
    now_iso: &str,
) -> Schedule {
    match existing {
        None => {
            if schedule.id.is_empty() {
                schedule.id = new_id();
            }
            schedule.created_at = now_iso.to_string();
            schedule.last_run_at = None;
            if schedule.enabled {
                wallpaper_scheduler::refresh_next_run(&mut schedule, now);
            } else {
                schedule.next_run_at = None;
            }
        }
        Some(prev) => {
            schedule.id = prev.id.clone();
            schedule.created_at = prev.created_at.clone();
            schedule.last_run_at = prev.last_run_at.clone();
            if schedule.enabled {
                let had_valid_next = prev
                    .next_run_at
                    .as_deref()
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
                    .is_some();
                if !prev.enabled || !had_valid_next {
                    wallpaper_scheduler::refresh_next_run(&mut schedule, now);
                } else {
                    schedule.next_run_at = prev.next_run_at.clone();
                }
            } else {
                schedule.next_run_at = None;
            }
        }
    }
    schedule
}

fn save_schedule(state: &Arc<AppState>, mut schedule: Schedule, create: bool) -> Response {
    schedule.normalize_legacy();
    schedule.params.sanitize();
    if let Err(e) = schedule.validate() {
        return Response::error("invalid_schedule", e);
    }
    let existing = if create {
        None
    } else {
        match state.db.get_schedule(&schedule.id) {
            Some(prev) => Some(prev),
            None => return Response::error("not_found", "Schedule not found"),
        }
    };
    let now = chrono::Local::now();
    let schedule = resolve_schedule_for_save(
        schedule,
        existing.as_ref(),
        now.naive_local(),
        &now.to_rfc3339(),
    );
    match state.db.upsert_schedule(&schedule) {
        Ok(()) => Response::Schedules {
            schedules: state.db.list_schedules(),
        },
        Err(e) => Response::error("storage", format!("Failed to save schedule: {e}")),
    }
}

/// Apply the generated image of a completed job to the desktop (toast "set
/// wallpaper" action) and replace its completion toast with a localized
/// "wallpaper updated" notification carrying the undo action.
fn apply_job_wallpaper(state: &Arc<AppState>, job_id: &str) -> Response {
    let Some(job) = state.db.get_job(job_id) else {
        return Response::error("not_found", "Job not found");
    };
    let Some(path) = job
        .image_path
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
    else {
        return Response::error("not_found", "Job has no generated image");
    };
    if !Path::new(path).is_file() {
        return Response::error("not_found", "Generated wallpaper image does not exist");
    }
    let resp = apply_wallpaper(state, path, None, None, Some("desktop".to_string()));
    if matches!(resp, Response::Ok) {
        let settings = state.settings_snapshot();
        if settings.notifications_enabled {
            if let Some(notify) = crate::runner::completion_notify(
                &job,
                true,
                &settings.language,
                crate::runner::CompletionOutcome::AppliedDesktop,
            ) {
                state.push_action(notify);
            }
        }
    }
    resp
}

fn apply_wallpaper(
    state: &Arc<AppState>,
    path: &str,
    fit: Option<String>,
    monitor_id: Option<String>,
    target: Option<String>,
) -> Response {
    let p = Path::new(path);
    if !p.is_file() {
        return Response::error("not_found", "Wallpaper image file does not exist");
    }
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "bmp" | "webp") {
        return Response::error("invalid_request", "Unsupported wallpaper image format");
    }
    let target = match target.as_deref().map(str::trim) {
        None | Some("") => WallpaperTarget::Desktop,
        Some(raw) => match WallpaperTarget::parse(raw) {
            Some(t) => t,
            None => {
                return Response::error(
                    "invalid_request",
                    format!("Unknown wallpaper target '{raw}' (expected desktop, lock or both)"),
                )
            }
        },
    };
    if !state.inner.lock().unwrap().agent_online() {
        return Response::error(
            "agent_offline",
            "The Wallpaper AI user agent is not running in the desktop session. Start WallpaperAIUserAgent.exe or sign out and back in.",
        );
    }
    let settings = state.settings_snapshot();
    if target.applies_desktop() {
        state.push_action(WallpaperActionKind::Apply {
            path: path.to_string(),
            monitor_id: monitor_id.unwrap_or(settings.wallpaper_monitor),
            fit: fit.unwrap_or(settings.wallpaper_fit),
        });
    }
    if target.applies_lock() {
        state.push_action(WallpaperActionKind::ApplyLockScreen {
            path: path.to_string(),
        });
    }
    Response::Ok
}

fn loras_response(state: &Arc<AppState>) -> Response {
    // LoRA files copied into the loras folder outside Import are discovered
    // on every list request.
    state.rescan_library();
    Response::Loras {
        loras: state.db.list_loras(),
        loras_dir: state.loras_dir().to_string_lossy().to_string(),
    }
}

fn lora_extension_ok(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(ext.as_str(), "safetensors" | "ckpt" | "pt" | "pth" | "gguf" | "bin")
}

/// Whether `path` is a file strictly inside `dir`. Uses canonical paths when
/// both exist (Windows canonicalization normalizes drive-letter/directory case);
/// otherwise falls back to a case-insensitive component-prefix comparison.
fn path_inside_dir(path: &Path, dir: &Path) -> bool {
    if let (Ok(cp), Ok(cd)) = (std::fs::canonicalize(path), std::fs::canonicalize(dir)) {
        return cp.starts_with(&cd) && cp != cd;
    }
    let p = path.to_string_lossy().replace('/', "\\");
    let d = dir.to_string_lossy().replace('/', "\\");
    let d = d.trim_end_matches('\\');
    if d.is_empty() {
        return false;
    }
    let p_lower = p.to_ascii_lowercase();
    let d_lower = d.to_ascii_lowercase();
    p_lower.starts_with(&d_lower) && p_lower.as_bytes().get(d_lower.len()) == Some(&b'\\')
}

async fn import_lora(state: &Arc<AppState>, src_path: &str, copy_to_library: bool) -> Response {
    let src = Path::new(src_path);
    let Ok(meta) = std::fs::metadata(src) else {
        return Response::error("not_found", "LoRA file not found");
    };
    if !meta.is_file() {
        return Response::error("invalid_request", "The selected path is not a file");
    }
    if meta.len() < 4096 {
        return Response::error(
            "invalid_request",
            "The selected file is too small to be a LoRA adapter (minimum 4 KB)",
        );
    }
    if !lora_extension_ok(src) {
        return Response::error(
            "invalid_request",
            "Unsupported LoRA format. Use .safetensors (recommended), .ckpt, .pt, .pth, .gguf or .bin",
        );
    }
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("safetensors")
        .to_ascii_lowercase();
    let loras_dir = state.loras_dir();
    let src_canon = std::fs::canonicalize(src).unwrap_or_else(|_| src.to_path_buf());
    let dir_canon = std::fs::canonicalize(&loras_dir).unwrap_or_else(|_| loras_dir.clone());
    // `copy_to_library: false` registers the original file path as-is, so
    // large libraries on other drives are never duplicated onto the system
    // drive. Files already inside the LoRA folder are always used in place.
    let in_place = !copy_to_library || src_canon.parent() == Some(dir_canon.as_path());
    let dest = if in_place {
        src_canon.clone()
    } else {
        if let Err(e) = std::fs::create_dir_all(&loras_dir) {
            return Response::error(
                "io",
                format!(
                    "Failed to create the LoRA folder {}: {e}",
                    loras_dir.display()
                ),
            );
        }
        let stem = src
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "lora".into());
        let mut dest = loras_dir.join(format!("{stem}.{ext}"));
        let mut n = 1;
        while dest.exists() {
            dest = loras_dir.join(format!("{stem}-{n}.{ext}"));
            n += 1;
        }
        let src_owned = src.to_path_buf();
        let dest_clone = dest.clone();
        let copy = tokio::task::spawn_blocking(move || std::fs::copy(&src_owned, &dest_clone)).await;
        match copy {
            Ok(Ok(_)) => dest,
            Ok(Err(e)) => {
                return Response::error("io", format!("Failed to copy LoRA into the library: {e}"))
            }
            Err(e) => return Response::error("io", format!("Failed to copy LoRA: {e}")),
        }
    };
    let dest_str = dest.to_string_lossy().to_string();
    // Dedupe by canonical path too, so importing a file that already lives in
    // the loras folder (or the same source twice) never creates a second record.
    let dest_canon = std::fs::canonicalize(&dest).ok();
    let already = state.db.list_loras().into_iter().any(|l| {
        l.path == dest_str
            || dest_canon.as_ref().is_some_and(|d| {
                std::fs::canonicalize(&l.path).map(|p| &p == d).unwrap_or(false)
            })
    });
    if !already {
        let size = std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(meta.len());
        let name = dest
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "LoRA".into());
        let rec = LoraRecord {
            id: new_id(),
            name,
            file_name: dest
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string(),
            path: dest_str,
            size_bytes: size,
            status: "unverified".into(),
            message: "Imported; validated by the engine on the next generation that uses it".into(),
            added_at: now_rfc3339(),
        };
        if let Err(e) = state.db.upsert_lora(&rec) {
            return Response::error("storage", format!("Failed to register LoRA: {e}"));
        }
    }
    loras_response(state)
}

/// Why a LoRA adapter cannot be removed right now because a running or queued
/// job uses it. Names the adapter so bulk pre-flight errors are actionable.
fn lora_busy_reason(state: &Arc<AppState>, lora: &LoraRecord) -> Option<String> {
    let id = lora.id.as_str();
    let inner = state.inner.lock().unwrap();
    let in_use = |j: &Job| j.params.loras.iter().any(|r| r.lora_id == id);
    if inner.active.as_ref().map(in_use).unwrap_or(false) {
        return Some(format!(
            "LoRA adapter '{}' ({}) is used by a running job",
            lora.name, lora.id
        ));
    }
    if inner.queue.iter().any(in_use) {
        return Some(format!(
            "LoRA adapter '{}' ({}) is used by a queued job",
            lora.name, lora.id
        ));
    }
    None
}

/// Delete a LoRA adapter record, its backing file when it lives inside the
/// configured LoRA folder, and every stored reference (settings default LoRAs,
/// schedules and model bindings via the DB). Returns whether the file was
/// removed.
fn delete_lora_and_references(state: &Arc<AppState>, lora: &LoraRecord) -> bool {
    let path = std::path::PathBuf::from(&lora.path);
    let loras_dir = state.loras_dir();
    let mut file_removed = false;
    if !lora.path.trim().is_empty() && path_inside_dir(&path, &loras_dir) {
        match std::fs::remove_file(&path) {
            Ok(()) => {
                file_removed = true;
                tracing::info!("Deleted LoRA file {}", path.display());
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => tracing::warn!("Failed to delete LoRA file {}: {e}", path.display()),
        }
    } else if !lora.path.trim().is_empty() {
        tracing::info!(
            "LoRA file {} is outside the configured LoRA folder {} and was kept",
            lora.path,
            loras_dir.display()
        );
    }
    state.db.delete_lora(&lora.id);
    // Drop references from settings and schedules.
    {
        let mut store = state.settings.lock().unwrap();
        let mut s = store.get().clone();
        let before = s.default_loras.len();
        s.default_loras.retain(|r| r.lora_id != lora.id);
        if s.default_loras.len() != before {
            let _ = store.set(s);
        }
    }
    for mut sch in state.db.list_schedules() {
        if let Some(list) = sch.params.loras.as_mut() {
            let before = list.len();
            list.retain(|r| r.lora_id != lora.id);
            if list.len() != before {
                let _ = state.db.upsert_schedule(&sch);
            }
        }
    }
    file_removed
}

fn remove_lora(state: &Arc<AppState>, lora_id: &str) -> Result<(), String> {
    let l = state
        .db
        .get_lora(lora_id)
        .ok_or_else(|| "LoRA adapter not found".to_string())?;
    if let Some(reason) = lora_busy_reason(state, &l) {
        return Err(reason);
    }
    let file_removed = delete_lora_and_references(state, &l);
    tracing::info!(
        "Removed LoRA adapter '{}' ({}) from the library (file deleted: {file_removed})",
        l.name,
        l.id
    );
    Ok(())
}

/// Replace the LoRA adapters inherited by a model. Only adapters that exist in
/// the library and can be used (not `missing` / `unsupported`) are accepted.
fn set_model_loras(state: &Arc<AppState>, model_id: &str, loras: &[LoraRef]) -> Response {
    let Some(model) = state.db.get_model(model_id) else {
        return Response::error("not_found", "Model not found");
    };
    if loras.len() > 16 {
        return Response::error(
            "invalid_request",
            "At most 16 LoRA adapters can be inherited by one model",
        );
    }
    let library = state.db.list_loras();
    let mut seen = std::collections::HashSet::new();
    let mut clean: Vec<LoraRef> = Vec::with_capacity(loras.len());
    for raw in loras {
        let id = raw.lora_id.trim();
        if id.is_empty() {
            return Response::error("invalid_request", "LoRA reference has no adapter id");
        }
        let Some(rec) = library.iter().find(|l| l.id == id) else {
            return Response::error(
                "invalid_request",
                format!("LoRA adapter '{id}' is not in the library"),
            );
        };
        if rec.status == "missing" || rec.status == "unsupported" {
            return Response::error(
                "invalid_request",
                format!(
                    "LoRA adapter '{}' cannot be used ({})",
                    rec.name,
                    if rec.status == "missing" { "file is missing" } else { "unsupported format" }
                ),
            );
        }
        if let Err(e) = raw.validate() {
            return Response::error("invalid_request", e);
        }
        if seen.insert(id.to_string()) {
            clean.push(LoraRef::new(id, raw.weight));
        }
    }
    match state.db.set_model_loras(&model.id, &clean) {
        Ok(()) => {
            tracing::info!(
                "Model '{}' inherits {} LoRA adapter(s): {}",
                model.file_name,
                clean.len(),
                clean
                    .iter()
                    .map(|l| format!("{}@{}", l.lora_id, l.weight))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            state.refresh_summaries();
            Response::Models {
                models: state.db.list_models(),
                models_dir: state.models_dir().to_string_lossy().to_string(),
            }
        }
        Err(e) => Response::error("storage", format!("Failed to save model LoRAs: {e}")),
    }
}

async fn import_model(state: &Arc<AppState>, src_path: &str, copy_to_library: bool) -> Response {
    let src = Path::new(src_path);
    let Ok(meta) = std::fs::metadata(src) else {
        return Response::error("not_found", "Model file not found");
    };
    if !meta.is_file() {
        return Response::error("invalid_request", "The selected path is not a file");
    }
    if meta.len() < 1024 * 1024 {
        return Response::error("invalid_request", "The selected file is too small to be a model (minimum 1 MB)");
    }
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !matches!(ext.as_str(), "gguf" | "safetensors" | "ckpt" | "bin") {
        return Response::error(
            "invalid_request",
            "Unsupported model format. Use .gguf (recommended), .safetensors or .ckpt",
        );
    }
    let models_dir = state.models_dir();
    let src_canon = std::fs::canonicalize(src).unwrap_or_else(|_| src.to_path_buf());
    let dir_canon = std::fs::canonicalize(&models_dir).unwrap_or_else(|_| models_dir.clone());
    // `copy_to_library: false` registers the original file path as-is, so
    // models stored on another drive are used in place without copying them
    // onto the system drive. Files already inside the models folder are
    // always used in place.
    let in_place = !copy_to_library || src_canon.parent() == Some(dir_canon.as_path());
    let dest = if in_place {
        src_canon.clone()
    } else {
        if let Err(e) = std::fs::create_dir_all(&models_dir) {
            return Response::error(
                "io",
                format!(
                    "Failed to create the models folder {}: {e}",
                    models_dir.display()
                ),
            );
        }
        let mut name = src
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| format!("model.{ext}"));
        let mut dest = models_dir.join(&name);
        let mut n = 1;
        while dest.exists() {
            let stem = src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "model".into());
            name = format!("{stem}-{n}.{ext}");
            dest = models_dir.join(&name);
            n += 1;
        }
        let src_owned = src.to_path_buf();
        let dest_clone = dest.clone();
        let copy = tokio::task::spawn_blocking(move || std::fs::copy(&src_owned, &dest_clone)).await;
        match copy {
            Ok(Ok(_)) => dest,
            Ok(Err(e)) => return Response::error("io", format!("Failed to copy model into the library: {e}")),
            Err(e) => return Response::error("io", format!("Failed to copy model: {e}")),
        }
    };
    let dest_str = dest.to_string_lossy().to_string();
    let size = std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(meta.len());
    // Dedupe by canonical path as well, so referencing the same external file
    // twice (or via a different spelling of its path) never creates a second
    // record.
    let existing = state.db.get_model_by_path(&dest_str).or_else(|| {
        let dcanon = std::fs::canonicalize(&dest).ok()?;
        state.db.list_models().into_iter().find(|m| {
            std::fs::canonicalize(&m.path)
                .map(|p| p == dcanon)
                .unwrap_or(false)
        })
    });
    let rec = if let Some(existing) = existing {
        existing
    } else {
        let rec = ModelRecord {
            id: new_id(),
            file_name: dest.file_name().unwrap_or_default().to_string_lossy().to_string(),
            path: dest_str.clone(),
            size_bytes: size,
            family: String::new(),
            status: "unverified".into(),
            message: "Imported; validating...".into(),
            added_at: now_rfc3339(),
            is_default: false,
            loras: Vec::new(),
        };
        if let Err(e) = state.db.upsert_model(&rec) {
            return Response::error("storage", format!("Failed to register model: {e}"));
        }
        rec
    };
    // Make it the default when nothing is configured yet.
    {
        let settings = state.settings_snapshot();
        if settings.default_model_id.is_empty() || state.db.get_model(&settings.default_model_id).is_none() {
            let mut s = settings.clone();
            s.default_model_id = rec.id.clone();
            if let Ok(mut store) = state.settings.lock() {
                let _ = store.set(s);
            }
        }
    }
    // Real validation: the worker loads the model with the default engine.
    let _ = probe_model(state, &rec.id).await;
    state.refresh_summaries();
    Response::Models {
        models: state.db.list_models(),
        models_dir: models_dir.to_string_lossy().to_string(),
    }
}

async fn probe_model(state: &Arc<AppState>, model_id: &str) -> Response {
    let Some(m) = state.db.get_model(model_id) else {
        return Response::error("not_found", "Model not found");
    };
    if !Path::new(&m.path).is_file() {
        let mut m2 = m.clone();
        m2.status = "missing".into();
        m2.message = "File is missing from disk".into();
        let _ = state.db.upsert_model(&m2);
        return Response::ProbeResult {
            ok: false,
            model_name: String::new(),
            message: m2.message,
        };
    }
    let (tx, rx) = oneshot::channel();
    if state
        .job_tx
        .send(JobCommand::Probe {
            model_id: m.id.clone(),
            model_path: m.path.clone(),
            respond: tx,
        })
        .is_err()
    {
        return Response::error("unavailable", "Job runner is not available");
    }
    match tokio::time::timeout(Duration::from_secs(620), rx).await {
        Ok(Ok(Ok(model_name))) => {
            let mut m2 = m.clone();
            m2.status = "ready".into();
            m2.family = model_name.clone();
            m2.message = "Validated: the engine loaded the model successfully".into();
            let _ = state.db.upsert_model(&m2);
            state.refresh_summaries();
            Response::ProbeResult {
                ok: true,
                model_name,
                message: m2.message,
            }
        }
        Ok(Ok(Err(e))) => {
            let busy = e.to_ascii_lowercase().contains("busy");
            let mut m2 = m.clone();
            if busy {
                m2.message = "Validation postponed: the worker is generating an image; it will be validated on first use".into();
            } else {
                m2.status = "unsupported".into();
                m2.message = e.clone();
            }
            let _ = state.db.upsert_model(&m2);
            state.refresh_summaries();
            if busy {
                Response::ProbeResult {
                    ok: false,
                    model_name: String::new(),
                    message: m2.message,
                }
            } else {
                Response::ProbeResult {
                    ok: false,
                    model_name: String::new(),
                    message: e,
                }
            }
        }
        Ok(Err(_)) => Response::error("unavailable", "Model validation was interrupted"),
        Err(_) => Response::error("timeout", "Model validation timed out"),
    }
}

fn remove_model(state: &Arc<AppState>, model_id: &str, delete_loras: bool) -> Result<(), String> {
    let m = state.db.get_model(model_id).ok_or_else(|| "Model not found".to_string())?;
    let active_uses = state
        .inner
        .lock()
        .unwrap()
        .active
        .as_ref()
        .map(|j| j.params.model_id == model_id)
        .unwrap_or(false);
    if active_uses {
        return Err("The model is currently in use by a running job".into());
    }
    // Collect the bound LoRAs and pre-flight every existing one before any
    // destructive change, so a busy adapter aborts the whole request safely.
    let mut bound_loras: Vec<LoraRecord> = Vec::new();
    if delete_loras {
        let mut seen = std::collections::HashSet::new();
        let bound = state.db.model_loras(model_id);
        for l in bound {
            let id = l.lora_id.trim();
            if id.is_empty() || !seen.insert(id.to_string()) {
                continue;
            }
            let Some(rec) = state.db.get_lora(id) else { continue };
            if let Some(reason) = lora_busy_reason(state, &rec) {
                return Err(format!(
                    "The model was not deleted because its bound LoRA adapter cannot be removed: {reason}"
                ));
            }
            bound_loras.push(rec);
        }
    }
    let models_dir = state.models_dir();
    let path = std::path::PathBuf::from(&m.path);
    let mut model_file_removed = false;
    if !m.path.trim().is_empty() && path_inside_dir(&path, &models_dir) {
        match std::fs::remove_file(&path) {
            Ok(()) => {
                model_file_removed = true;
                tracing::info!("Deleted model file {}", path.display());
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => tracing::warn!("Failed to delete model file {}: {e}", path.display()),
        }
    } else if !m.path.trim().is_empty() {
        tracing::info!(
            "Model file {} is outside the configured models folder {} and was kept",
            m.path,
            models_dir.display()
        );
    }
    state.db.delete_model(model_id);
    tracing::info!(
        "Removed model '{}' ({}) from the library (file deleted: {model_file_removed}, delete_loras: {delete_loras})",
        m.file_name,
        model_id
    );
    if delete_loras {
        for lora in &bound_loras {
            let file_removed = delete_lora_and_references(state, lora);
            tracing::info!(
                "Removed model-bound LoRA adapter '{}' ({}) (file deleted: {file_removed})",
                lora.name,
                lora.id
            );
        }
    }
    let settings = state.settings_snapshot();
    if settings.default_model_id == model_id {
        let mut s = settings;
        s.default_model_id = state.db.list_models().first().map(|m| m.id.clone()).unwrap_or_default();
        let mut store = state.settings.lock().unwrap();
        let _ = store.set(s);
    }
    state.refresh_summaries();
    Ok(())
}
