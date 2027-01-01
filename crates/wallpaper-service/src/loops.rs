//! Periodic background work: schedule firing, wallpaper rotation and idle /
//! lock-triggered (background) generation.
//!
//! Every background job is gated by explicit pre-run conditions evaluated
//! before anything is enqueued: an interactive user must be signed in, the
//! scheduler must not be paused, the worker must be free, the battery policy
//! must allow it and any per-schedule / per-trigger CPU, RAM, idle or lock
//! checks must pass.

use crate::appmetrics::GpuTickSample;
use crate::runner::{FireError, JobCommand};
use crate::state::{new_id, AppState, Presence};
use chrono::{DateTime, Local, NaiveDateTime};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use wallpaper_core::*;
use wallpaper_scheduler as sched;

/// How long a due schedule may be deferred while its pre-run conditions fail
/// before the occurrence is skipped (and logged) instead of retried forever.
/// Schedules with `require_locked` wait for the lock event instead.
const SCHEDULE_LATE_GRACE_SECS: i64 = 15 * 60;
/// Re-check interval for a deferred schedule.
const SCHEDULE_RETRY_SECS: u64 = 30;
/// Minimum time between runs of an idle-trigger schedule (same cadence as the
/// global idle generation trigger).
const IDLE_SCHEDULE_COOLDOWN_SECS: u64 = 30 * 60;
/// Retry delay after an idle schedule failed to enqueue for a non-memory reason.
const IDLE_SCHEDULE_ERROR_RETRY_SECS: i64 = 10 * 60;
/// Minimum interval between repeated deferral log lines for the same schedule
/// and deferral reason category. The schedule is still re-checked every
/// [`SCHEDULE_RETRY_SECS`]; only the log output is throttled.
const SCHEDULE_DEFER_LOG_SECS: u64 = 5 * 60;
/// Cooldown between lock-triggered generations.
const LOCK_COOLDOWN_SECS: u64 = 5 * 60;
/// Backoff before re-evaluating a lock-triggered generation that was deferred
/// because of insufficient memory (the 5-minute cooldown is not consumed).
const TRIGGER_MEMORY_RETRY_SECS: u64 = 30;

/// Consecutive 5s background-loop ticks of pressure required before pausing a
/// running background job, or of clear conditions before resuming a paused one.
const PREEMPT_CONFIRM_TICKS: u32 = 2;
/// If a Pause command was sent but the job's stage is still not `"paused"`
/// (runner failed to suspend or ignored the command), re-send Pause after this
/// many further 5s ticks while pressure persists (~10s), instead of suppressing
/// Pause attempts forever.
const PREEMPT_PAUSE_RETRY_TICKS: u32 = 2;

/// Whether the effective backend for a job/trigger is CPU.
///
/// An explicit non-empty override wins (`Some("cpu")`); otherwise the global
/// settings backend decides (`settings.backend == "cpu"`). `"auto"`, `"cuda"`
/// and `"vulkan"` are treated as non-CPU (GPU conditions apply).
fn effective_cpu_backend(override_backend: Option<&str>, global_backend: &str) -> bool {
    let explicit = override_backend.map(str::trim).filter(|s| !s.is_empty());
    match explicit {
        Some(b) => b.eq_ignore_ascii_case("cpu"),
        None => global_backend.trim().eq_ignore_ascii_case("cpu"),
    }
}

/// GPU condition threshold for automatic lock/idle triggers: disabled on CPU
/// backends and when no GPU reading is available (fail-open for automatic
/// triggers so upgraded systems without working GPU counters keep generating).
fn auto_trigger_gpu_threshold(
    idle_gpu_below: f32,
    cpu_backend: bool,
    gpu_total: Option<f32>,
) -> f32 {
    if cpu_backend || gpu_total.is_none() || idle_gpu_below <= 0.0 {
        0.0
    } else {
        idle_gpu_below
    }
}

/// Whether the automatic idle trigger's GPU-idle requirement is satisfied.
/// CPU backends and disabled thresholds skip the check; an unavailable GPU
/// reading (None) also passes (fail-open), while a real reading must be at or
/// below the threshold. Explicit per-schedule GPU limits remain fail-closed in
/// the scheduler.
fn auto_trigger_gpu_ok(
    idle_gpu_below: f32,
    cpu_backend: bool,
    gpu_total: Option<f32>,
) -> bool {
    if cpu_backend || idle_gpu_below <= 0.0 {
        return true;
    }
    match gpu_total {
        Some(g) => g <= idle_gpu_below,
        None => true,
    }
}

/// External (non-worker) CPU load percent.
///
/// `system_cpu` (from `SystemSampler`) and `worker_cpu` (from
/// `AppMetricsSampler::worker_cpu_percent`/`sample`) are both normalized to
/// percent of total machine CPU capacity (0..=100), so the worker's own
/// contribution is subtracted directly. If a caller supplies a per-core sum
/// (>100), it is normalized by `logical_cpus` first. Non-finite inputs are
/// sanitized to 0 so a bad sample cannot manufacture CPU pressure.
fn external_cpu_percent(system_cpu: f32, logical_cpus: u32, worker_cpu: f32) -> f32 {
    let system = if system_cpu.is_finite() {
        system_cpu.clamp(0.0, 100.0)
    } else {
        0.0
    };
    let mut own = if worker_cpu.is_finite() {
        worker_cpu.max(0.0)
    } else {
        0.0
    };
    if own > 100.0 {
        own /= logical_cpus.max(1) as f32;
    }
    (system - own).clamp(0.0, 100.0)
}

/// Background/scheduled/quiet jobs in the running (or paused) state are
/// eligible for preemption; manual jobs are never touched and a job already
/// being cancelled is left alone.
fn preempt_eligible(status: &JobStatus, is_background: bool, stage: &str) -> bool {
    matches!(status, JobStatus::Running) && is_background && stage != "cancelling"
}

/// Whether the signed-in interactive user counts as actively using the
/// desktop for preemption. Uses the agent-reported, session-aware idle time
/// from `Presence` (the local `SystemMetrics.idle_secs` timer is session-local
/// and meaningless in service session 0, where it is time since boot).
fn preempt_user_active(
    preempt_on_user_activity: bool,
    has_user: bool,
    locked: bool,
    presence_idle_secs: u64,
    away_minutes: u32,
) -> bool {
    preempt_on_user_activity
        && has_user
        && !locked
        && presence_idle_secs < away_minutes as u64 * 60
}

/// Inputs for the pure soft-pressure decision helper.
#[derive(Clone, Debug, Default)]
struct PressureSignals {
    user_active: bool,
    scheduler_paused: bool,
    on_battery_pause: bool,
    external_cpu_percent: Option<f32>,
    max_cpu_percent: f32,
    external_gpu_percent: Option<f32>,
    max_gpu_percent: f32,
    gpu_applicable: bool,
    avail_ram_mb: u64,
    min_free_ram_mb: u64,
}

/// Soft pressure reasons for pausing a background job. An empty result means
/// conditions are clear. Unavailable external CPU/GPU readings (and GPU load
/// on a CPU backend) never produce pressure on their own.
fn soft_pressure_reasons(s: &PressureSignals) -> Vec<&'static str> {
    let mut reasons = Vec::new();
    if s.user_active {
        reasons.push("user-active");
    }
    if s.scheduler_paused {
        reasons.push("scheduler-paused");
    }
    if s.on_battery_pause {
        reasons.push("battery");
    }
    if s.max_cpu_percent > 0.0 {
        if let Some(cpu) = s.external_cpu_percent {
            if cpu > s.max_cpu_percent {
                reasons.push("external-cpu");
            }
        }
    }
    if s.gpu_applicable && s.max_gpu_percent > 0.0 {
        if let Some(gpu) = s.external_gpu_percent {
            if gpu > s.max_gpu_percent {
                reasons.push("external-gpu");
            }
        }
    }
    if s.min_free_ram_mb > 0 && s.avail_ram_mb < s.min_free_ram_mb {
        reasons.push("low-ram");
    }
    reasons
}

/// Soft pressure reasons that may pause a background job.
///
/// When the user chose "Continue anyway" for this job, only non-resource
/// waiting conditions are bypassed (`user-active`, `scheduler-paused`,
/// `battery`). PC resource limits (external CPU/GPU load and the soft free-RAM
/// threshold) still pause the job with their concrete reasons; hard resource
/// safety (critical free RAM -> PreemptCancel) is decided separately and also
/// still applies.
fn preemption_soft_reasons(s: &PressureSignals, resume_override: bool) -> Vec<&'static str> {
    let reasons = soft_pressure_reasons(s);
    if resume_override {
        reasons
            .into_iter()
            .filter(|r| matches!(*r, "external-cpu" | "external-gpu" | "low-ram"))
            .collect()
    } else {
        reasons
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PreemptAction {
    Pause { job_id: String },
    Resume { job_id: String },
    Cancel { job_id: String, reason: String },
}

/// Hysteresis controller for preemption across 5s ticks.
///
/// * Two consecutive pressure ticks while running -> Pause.
/// * If the stage stays non-paused while pressure persists, Pause is re-sent
///   after [`PREEMPT_PAUSE_RETRY_TICKS`] ticks (bounded retry, not every tick).
/// * Critical free-RAM shortage -> immediate PreemptCancel (once per job).
/// * While paused, two consecutive clear ticks -> Resume (once).
/// * Streaks reset on job change and stage change; duplicates are suppressed
///   while the runner applies a command / the stage actually becomes paused.
#[derive(Default)]
struct PreemptController {
    job_id: Option<String>,
    stage: Option<String>,
    pause_streak: u32,
    resume_streak: u32,
    pause_sent: bool,
    pause_retry_ticks: u32,
    resume_sent: bool,
    cancel_sent: bool,
}

impl PreemptController {
    fn reset(&mut self) {
        *self = Self::default();
    }

    fn observe(
        &mut self,
        job_id: &str,
        stage: &str,
        pressure: bool,
        critical_reason: Option<&str>,
    ) -> Option<PreemptAction> {
        if self.job_id.as_deref() != Some(job_id) {
            self.job_id = Some(job_id.to_string());
            self.stage = None;
            self.pause_streak = 0;
            self.resume_streak = 0;
            self.pause_sent = false;
            self.pause_retry_ticks = 0;
            self.resume_sent = false;
            self.cancel_sent = false;
        }
        if self.stage.as_deref() != Some(stage) {
            self.stage = Some(stage.to_string());
            self.pause_streak = 0;
            self.resume_streak = 0;
            self.pause_sent = false;
            self.pause_retry_ticks = 0;
            self.resume_sent = false;
        }
        if self.cancel_sent {
            return None;
        }
        if let Some(reason) = critical_reason {
            self.cancel_sent = true;
            return Some(PreemptAction::Cancel {
                job_id: job_id.to_string(),
                reason: reason.to_string(),
            });
        }
        if stage == "paused" {
            self.pause_streak = 0;
            self.pause_sent = false;
            self.pause_retry_ticks = 0;
            if pressure {
                self.resume_streak = 0;
                None
            } else {
                self.resume_streak = self.resume_streak.saturating_add(1);
                if self.resume_streak >= PREEMPT_CONFIRM_TICKS && !self.resume_sent {
                    self.resume_sent = true;
                    Some(PreemptAction::Resume {
                        job_id: job_id.to_string(),
                    })
                } else {
                    None
                }
            }
        } else {
            self.resume_streak = 0;
            self.resume_sent = false;
            if pressure {
                self.pause_streak = self.pause_streak.saturating_add(1);
                if self.pause_streak < PREEMPT_CONFIRM_TICKS {
                    return None;
                }
                if !self.pause_sent {
                    self.pause_sent = true;
                    self.pause_retry_ticks = PREEMPT_PAUSE_RETRY_TICKS;
                    return Some(PreemptAction::Pause {
                        job_id: job_id.to_string(),
                    });
                }
                // Pause was sent earlier but the stage is still not "paused":
                // retry only after the bounded window so we neither give up
                // forever nor spam a command every tick.
                if self.pause_retry_ticks > 0 {
                    self.pause_retry_ticks -= 1;
                }
                if self.pause_retry_ticks == 0 {
                    self.pause_retry_ticks = PREEMPT_PAUSE_RETRY_TICKS;
                    Some(PreemptAction::Pause {
                        job_id: job_id.to_string(),
                    })
                } else {
                    None
                }
            } else {
                self.pause_streak = 0;
                self.pause_sent = false;
                self.pause_retry_ticks = 0;
                None
            }
        }
    }
}

/// Ensures a background job left in `stage == "paused"` is resumed once when
/// preemption no longer applies to it (preemption disabled, or the active job
/// no longer matches the eligibility criteria). Tracks the job id / sent flag
/// so repeated ticks do not resend Resume; state is cleared when the active
/// job changes or finishes, and re-armed when the job is no longer paused.
#[derive(Default)]
struct PausedJobResumeGuard {
    job_id: Option<String>,
    sent: bool,
}

impl PausedJobResumeGuard {
    /// Returns `Some(job_id)` when a forced Resume should be sent this tick.
    ///
    /// * `active_job_id`: id of the currently active job, if any.
    /// * `paused_background`: active job is a background job with stage `"paused"`.
    /// * `needs_forced_resume`: it is paused and no longer eligible for the
    ///   normal preemption controller (e.g. preemption disabled or not Running).
    fn observe(
        &mut self,
        active_job_id: Option<&str>,
        paused_background: bool,
        needs_forced_resume: bool,
    ) -> Option<String> {
        let Some(id) = active_job_id else {
            self.job_id = None;
            self.sent = false;
            return None;
        };
        if self.job_id.as_deref() != Some(id) {
            self.job_id = Some(id.to_string());
            self.sent = false;
        }
        if !paused_background {
            // No longer paused (resumed/cancelled/new stage): re-arm for a
            // possible future pause of this same job.
            self.sent = false;
            return None;
        }
        if !needs_forced_resume {
            // Normal preemption controller owns this paused job again; re-arm
            // so a later loss of eligibility can still resume it once.
            self.sent = false;
            return None;
        }
        if !self.sent {
            self.sent = true;
            return Some(id.to_string());
        }
        None
    }

    fn mark_sent(&mut self) {
        if self.job_id.is_some() {
            self.sent = true;
        }
    }
}

pub async fn run_background_loops(state: Arc<AppState>) {
    let mut last_sched_tick = Instant::now() - Duration::from_secs(60);
    let mut last_library_scan = Instant::now();
    let mut rotation_anchor = Instant::now();
    let mut idle_since: Option<Instant> = None;
    let mut idle_next_allowed = Instant::now();
    let mut lock_next_allowed = Instant::now();
    let mut lock_pending = false;
    let mut lock_memory_retry_at: Option<Instant> = None;
    let mut was_locked = false;
    let mut sched_retry: HashMap<String, Instant> = HashMap::new();
    // Last emitted deferral log per schedule: (timestamp, reason category).
    let mut sched_defer_log: HashMap<String, (Instant, String)> = HashMap::new();
    let mut preempt = PreemptController::default();
    let mut paused_resume = PausedJobResumeGuard::default();

    let _ = state.sync_owner();
    loop {
        tokio::time::sleep(Duration::from_secs(5)).await;
        if state.inner.lock().unwrap().shutdown {
            break;
        }
        // Keep the interactive owner in sync (also catches sign-out/user
        // switches when no agent poll arrives).
        let _ = state.sync_owner();
        let settings = state.settings_snapshot();
        let presence = state.presence();
        // Snapshot the active job and worker pid with a brief lock before GPU
        // sampling: one PDH snapshot per tick yields both the system total and
        // the external (worker-excluded) GPU load for preemption.
        let (active_job, worker_pid_hint) = {
            let inner = state.inner.lock().unwrap();
            (inner.active.clone(), inner.worker.pid)
        };
        let active_worker_pid = active_job.as_ref().and_then(|j| {
            j.worker_pid
                .filter(|p| *p != 0)
                .or_else(|| worker_pid_hint.filter(|p| *p != 0))
        });
        // Sample worker CPU every tick only while a preempt-eligible
        // background job has a worker, so the delta window stays fresh and is
        // reset otherwise.
        let preempt_worker_pid = match &active_job {
            Some(j)
                if settings.preempt_enabled
                    && preempt_eligible(&j.status, j.params.is_background(), &j.stage) =>
            {
                active_worker_pid
            }
            _ => None,
        };
        // CPU/RAM/battery sampling is blocking; keep it off the async workers.
        let sys_state = state.clone();
        let metrics = tokio::task::spawn_blocking(move || sys_state.sys.lock().unwrap().sample())
            .await
            .unwrap_or_default();
        // ONE GPU PDH collection per 5s tick: system-wide utilization is reused
        // by schedule/lock/idle pre-run checks, and external utilization
        // (excluding the active worker pid) drives preemption.
        let gpu_state = state.clone();
        let (gpu_tick, worker_cpu) = tokio::task::spawn_blocking(move || {
            let mut sampler = gpu_state.app_metrics.lock().unwrap();
            let gpu = sampler.gpu_tick_sample(active_worker_pid);
            let worker_cpu = sampler.sample_worker_cpu(preempt_worker_pid);
            (gpu, worker_cpu)
        })
        .await
        .unwrap_or_else(|_| (GpuTickSample::default(), None));
        let gpu_total = gpu_tick.system_gpu_percent;
        let external_gpu = gpu_tick.external_gpu_percent;
        // ---- models / LoRAs folder auto-discovery ----
        // Files copied into the library folders with Explorer show up without
        // going through Import (GET_MODELS/GET_LORAS also rescan on demand).
        if last_library_scan.elapsed() >= Duration::from_secs(10) {
            last_library_scan = Instant::now();
            let scan_state = state.clone();
            let _ = tokio::task::spawn_blocking(move || scan_state.rescan_library()).await;
        }
        let (paused, busy) = {
            let inner = state.inner.lock().unwrap();
            (inner.scheduler_paused, inner.active.is_some() || !inner.queue.is_empty())
        };

        // ---- schedules ----
        // Schedules run only while an interactive user owns the session; a
        // different/newly signed-in user cancels the previous user's work and
        // the scheduler serves only the current user.
        if last_sched_tick.elapsed() >= Duration::from_secs(10) {
            last_sched_tick = Instant::now();
            tick_schedules(
                &state,
                &settings,
                paused,
                &presence,
                &metrics,
                gpu_total,
                &mut sched_retry,
                &mut sched_defer_log,
            );
        }

        // ---- rotation ----
        if settings.rotation_enabled {
            let interval = Duration::from_secs(settings.rotation_interval_minutes.max(1) as u64 * 60);
            if rotation_anchor.elapsed() >= interval {
                rotation_anchor = Instant::now();
                rotate_wallpaper(&state, &settings);
            }
        } else {
            rotation_anchor = Instant::now();
        }

        // ---- lock event trigger (checked every loop) ----
        let locked_now = presence.has_user && presence.locked;
        if !locked_now {
            lock_pending = false;
            lock_memory_retry_at = None;
        }
        if locked_now && !was_locked && settings.lock_generation_enabled {
            if Instant::now() >= lock_next_allowed {
                lock_pending = true;
                lock_memory_retry_at = None;
                tracing::info!(
                    "Desktop locked: evaluating lock-triggered background generation (pre-checks: paused={paused}, busy={busy}, cpu={:.1}%, free RAM={} MB)",
                    metrics.cpu_percent,
                    metrics.avail_ram_mb
                );
            } else {
                tracing::debug!("Lock-triggered generation skipped: cooldown active");
            }
        }
        was_locked = locked_now;
        if lock_pending && locked_now {
            let now = Instant::now();
            // A memory refusal retries after a short backoff without dropping
            // the pending lock trigger or consuming the 5-minute cooldown.
            if lock_memory_retry_at.map(|t| now < t).unwrap_or(false) {
                tracing::debug!(
                    "Lock-triggered generation still deferred: waiting for free memory before retrying"
                );
            } else {
                let cpu_backend = effective_cpu_backend(None, &settings.backend);
                // Automatic lock/idle triggers must not fail closed on machines
                // where GPU counters are unavailable (upgraded systems with the
                // default idle_gpu_below = 20): skip the GPU check when no
                // reading exists, but still enforce it when a value is present
                // and the backend is not CPU.
                let lock_gpu_threshold =
                    auto_trigger_gpu_threshold(settings.idle_gpu_below, cpu_backend, gpu_total);
                let req = sched::RunConditions {
                    max_cpu_percent: settings.idle_cpu_below,
                    min_free_ram_mb: settings.idle_min_free_ram_mb,
                    max_gpu_percent: lock_gpu_threshold,
                    ..Default::default()
                };
                let gpu_input = if cpu_backend { None } else { gpu_total };
                let input = condition_input(&presence, paused, busy, &metrics, &settings, gpu_input);
                match sched::evaluate_conditions(&req, &input) {
                    Ok(()) => match fire_trigger_job(&state, &settings, "lock") {
                        Ok(()) => {
                            lock_pending = false;
                            lock_memory_retry_at = None;
                            lock_next_allowed = Instant::now() + Duration::from_secs(LOCK_COOLDOWN_SECS);
                        }
                        Err(FireError::Memory(reason)) => {
                            lock_memory_retry_at = Some(
                                Instant::now()
                                    + Duration::from_secs(TRIGGER_MEMORY_RETRY_SECS),
                            );
                            tracing::info!(
                                "Lock-triggered generation deferred: waiting for free memory (will re-check in {}s): {reason}",
                                TRIGGER_MEMORY_RETRY_SECS
                            );
                        }
                        Err(FireError::Other(e)) => {
                            lock_pending = false;
                            lock_memory_retry_at = None;
                            tracing::warn!("Lock-triggered generation could not be queued: {e}");
                        }
                    },
                    Err(reason) => {
                        tracing::debug!("Lock-triggered generation deferred: {reason}");
                    }
                }
            }
        }

        // ---- idle / smart resource generation ----
        {
            let battery_ok = !(settings.pause_on_battery && metrics.on_battery);
            // In a service (session 0) the local idle timer is meaningless, so
            // the idle time reported by the interactive desktop agent is used.
            let idle_secs = if presence.has_user { presence.idle_secs } else { 0 };
            let cpu_backend = effective_cpu_backend(None, &settings.backend);
            // Unavailable GPU reading passes/skips the automatic idle GPU check
            // (fail-open for idle/lock triggers); CPU backends skip it entirely.
            // Explicit per-schedule max_gpu_percent remains fail-closed.
            let gpu_idle_ok =
                auto_trigger_gpu_ok(settings.idle_gpu_below, cpu_backend, gpu_total);
            let conditions = settings.idle_generation_enabled
                && presence.has_user
                && !paused
                && !busy
                && battery_ok
                && Instant::now() >= idle_next_allowed
                && idle_secs >= settings.idle_minutes as u64 * 60
                && metrics.cpu_percent <= settings.idle_cpu_below
                && metrics.avail_ram_mb >= settings.idle_min_free_ram_mb
                && gpu_idle_ok;
            if conditions {
                let since = *idle_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= Duration::from_secs(30) {
                    match fire_trigger_job(&state, &settings, "idle") {
                        Ok(()) => {
                            idle_since = None;
                            idle_next_allowed = Instant::now() + Duration::from_secs(30 * 60);
                        }
                        Err(FireError::Memory(reason)) => {
                            // Not enough memory right now: restart the 30s hold
                            // and retry later without consuming the 30-minute
                            // idle cooldown.
                            idle_since = Some(Instant::now());
                            tracing::info!(
                                "Background generation (idle) deferred: waiting for free memory (will re-check after the 30s hold): {reason}"
                            );
                        }
                        Err(FireError::Other(e)) => {
                            idle_since = None;
                            idle_next_allowed = Instant::now() + Duration::from_secs(30 * 60);
                            tracing::warn!("Background generation (idle) skipped: {e}");
                        }
                    }
                }
            } else {
                idle_since = None;
            }
        }

        // ---- mid-generation preemption (background/scheduled/quiet jobs only) ----
        {
            let preempt_applies = active_job
                .as_ref()
                .map(|a| {
                    settings.preempt_enabled
                        && preempt_eligible(&a.status, a.params.is_background(), &a.stage)
                })
                .unwrap_or(false);
            let active_id = active_job.as_ref().map(|a| a.id.as_str());
            let paused_background = active_job
                .as_ref()
                .map(|a| a.params.is_background() && a.stage == "paused")
                .unwrap_or(false);
            let needs_forced_resume = paused_background && !preempt_applies;

            // If preemption no longer applies to a paused background job
            // (preemption disabled, or the active job no longer matches the
            // eligibility rules), resume it once so it can never stay suspended
            // forever.
            if let Some(job_id) =
                paused_resume.observe(active_id, paused_background, needs_forced_resume)
            {
                tracing::info!(
                    "Preemption: background job {} is no longer eligible for preemption; resuming paused generation",
                    job_id
                );
                let _ = state.job_tx.send(JobCommand::Resume { job_id });
            }

            if preempt_applies {
                let job = active_job.as_ref().unwrap();
                let job_id = job.id.clone();
                let stage = job.stage.clone();
                let cpu_backend = effective_cpu_backend(job.params.backend.as_deref(), &settings.backend);
                let gpu_applicable = !cpu_backend;
                let worker_pid = active_worker_pid;

                let critical_reason = if settings.preempt_critical_free_ram_mb > 0
                    && metrics.avail_ram_mb < settings.preempt_critical_free_ram_mb
                {
                    Some(format!(
                        "critical free RAM: {} MB available, below the {} MB critical threshold",
                        metrics.avail_ram_mb, settings.preempt_critical_free_ram_mb
                    ))
                } else {
                    None
                };

                let mut pressure_reasons: Vec<&'static str> = Vec::new();
                if critical_reason.is_none() {
                    let logical = if metrics.logical_cpus > 0 {
                        metrics.logical_cpus
                    } else {
                        sysinfo::logical_cpu_count()
                    };
                    // Worker CPU was sampled earlier this tick (every tick while
                    // a preemptible background job has a worker), so the delta
                    // window is fresh. External CPU = system load minus the
                    // worker's own normalized contribution. If the worker's own
                    // usage cannot be sampled we deliberately report None (no
                    // CPU pressure) rather than risk pausing the job because of
                    // its own CPU load.
                    let external_cpu = if settings.preempt_max_cpu_percent > 0.0 {
                        let system_cpu = metrics.cpu_percent;
                        if worker_pid.is_some() {
                            worker_cpu.map(|own| external_cpu_percent(system_cpu, logical, own))
                        } else {
                            Some(external_cpu_percent(system_cpu, logical, 0.0))
                        }
                    } else {
                        None
                    };

                    // External GPU comes from the same single PDH snapshot as
                    // the system sample and excludes the worker; unavailable
                    // readings mean "cannot distinguish" -> no GPU pressure.
                    let preempt_gpu = if gpu_applicable && settings.preempt_max_gpu_percent > 0.0 {
                        external_gpu
                    } else {
                        None
                    };

                    let user_active = preempt_user_active(
                        settings.preempt_on_user_activity,
                        presence.has_user,
                        presence.locked,
                        presence.idle_secs,
                        settings.away_minutes,
                    );

                    let signals = PressureSignals {
                        user_active,
                        scheduler_paused: paused,
                        on_battery_pause: settings.pause_on_battery && metrics.on_battery,
                        external_cpu_percent: external_cpu,
                        max_cpu_percent: settings.preempt_max_cpu_percent,
                        external_gpu_percent: preempt_gpu,
                        max_gpu_percent: settings.preempt_max_gpu_percent,
                        gpu_applicable,
                        avail_ram_mb: metrics.avail_ram_mb,
                        min_free_ram_mb: settings.preempt_min_free_ram_mb,
                    };
                    pressure_reasons = preemption_soft_reasons(&signals, job.resume_override);
                }

                let pressure = !pressure_reasons.is_empty();
                match preempt.observe(&job_id, &stage, pressure, critical_reason.as_deref()) {
                    Some(PreemptAction::Pause { job_id }) => {
                        // The snapshot was taken at the start of this tick: the
                        // user may have chosen "Continue anyway" meanwhile.
                        // The override bypasses only non-resource wait reasons;
                        // CPU/GPU/RAM pressure still pauses the job.
                        let override_now = {
                            let inner = state.inner.lock().unwrap();
                            inner
                                .active
                                .as_ref()
                                .map(|a| a.id == job_id && a.resume_override)
                                .unwrap_or(false)
                        };
                        let resource_blocked = pressure_reasons
                            .iter()
                            .any(|r| matches!(*r, "external-cpu" | "external-gpu" | "low-ram"));
                        if override_now && !resource_blocked {
                            tracing::info!(
                                "Preemption: not pausing job {} because the user chose to continue anyway",
                                job_id
                            );
                        } else {
                            tracing::info!(
                                "Preemption: pausing background job {} (pressure: {})",
                                job_id,
                                pressure_reasons.join(", ")
                            );
                            let reasons: Vec<String> = pressure_reasons
                                .iter()
                                .map(|r| (*r).to_string())
                                .collect();
                            let _ = state
                                .job_tx
                                .send(JobCommand::Pause { job_id, reasons });
                        }
                    }
                    Some(PreemptAction::Resume { job_id }) => {
                        paused_resume.mark_sent();
                        tracing::info!(
                            "Preemption: pressure cleared, resuming background job {}",
                            job_id
                        );
                        let _ = state.job_tx.send(JobCommand::Resume { job_id });
                    }
                    Some(PreemptAction::Cancel { job_id, reason }) => {
                        tracing::info!(
                            "Preemption: cancelling background job {} ({})",
                            job_id,
                            reason
                        );
                        let _ = state
                            .job_tx
                            .send(JobCommand::PreemptCancel { job_id, reason });
                    }
                    None => {}
                }
            } else {
                preempt.reset();
            }
        }
    }
}

fn condition_input(
    presence: &Presence,
    paused: bool,
    busy: bool,
    metrics: &SystemMetrics,
    settings: &Settings,
    gpu_percent: Option<f32>,
) -> sched::ConditionInput {
    sched::ConditionInput {
        has_user: presence.has_user,
        scheduler_paused: paused,
        busy,
        locked: presence.locked,
        idle_secs: presence.idle_secs,
        on_battery: metrics.on_battery,
        pause_on_battery: settings.pause_on_battery,
        cpu_percent: metrics.cpu_percent,
        avail_ram_mb: metrics.avail_ram_mb,
        gpu_percent,
    }
}

/// Parse a schedule's `next_run_at` into local time.
fn schedule_due_at(s: &Schedule) -> Option<DateTime<Local>> {
    s.next_run_at
        .as_deref()
        .and_then(|t| DateTime::parse_from_rfc3339(t).ok())
        .map(|d| d.with_timezone(&Local))
}

/// Build the UI-facing wait entry for a due schedule blocked by a condition.
fn schedule_wait(schedule_id: &str, key: &str, detail: &str) -> ScheduleWaitReason {
    ScheduleWaitReason {
        schedule_id: schedule_id.to_string(),
        key: key.to_string(),
        detail: detail.to_string(),
    }
}

fn tick_schedules(
    state: &Arc<AppState>,
    settings: &Settings,
    paused: bool,
    presence: &Presence,
    metrics: &SystemMetrics,
    gpu_percent: Option<f32>,
    retry: &mut HashMap<String, Instant>,
    defer_log: &mut HashMap<String, (Instant, String)>,
) {
    // An application update installer is being launched: do not start new
    // scheduled runs while the binaries are about to be replaced.
    if state.inner.lock().unwrap().update_install_locked() {
        retry.clear();
        defer_log.clear();
        return;
    }
    let now_local = Local::now();
    let now_naive = now_local.naive_local();
    let schedules = state.db.list_schedules();
    // Keep the previous wait reasons so a schedule in its 30s retry backoff
    // keeps reporting why it is waiting between retry ticks.
    let prev_waits = {
        let mut inner = state.inner.lock().unwrap();
        std::mem::take(&mut inner.schedule_waits)
    };
    let mut next_waits: std::collections::BTreeMap<String, ScheduleWaitReason> =
        std::collections::BTreeMap::new();
    if schedules.is_empty() {
        retry.clear();
        defer_log.clear();
        return;
    }
    if !presence.has_user {
        // Nobody is signed in to the interactive desktop: the scheduler must
        // not generate wallpapers for a user who is not there.
        retry.clear();
        defer_log.clear();
        for s in &schedules {
            if s.enabled
                && schedule_due_at(s)
                    .map(|d| d <= now_local)
                    .unwrap_or(false)
            {
                next_waits.insert(
                    s.id.clone(),
                    schedule_wait(&s.id, "no-user", "no interactive user is signed in"),
                );
            }
        }
        state.inner.lock().unwrap().schedule_waits = next_waits;
        return;
    }
    let mut rng = rand::thread_rng();
    for mut s in schedules {
        if !s.enabled {
            retry.remove(&s.id);
            defer_log.remove(&s.id);
            continue;
        }
        if s.next_run_at.is_none() && s.mode != "once" {
            sched::refresh_next_run(&mut s, now_naive);
            let _ = state.db.upsert_schedule(&s);
            defer_log.remove(&s.id);
            continue;
        }
        let due_at = schedule_due_at(&s);
        let due = due_at.map(|d| d <= now_local).unwrap_or(false);
        if !due {
            retry.remove(&s.id);
            defer_log.remove(&s.id);
            continue;
        }
        if paused {
            continue;
        }
        let now = Instant::now();
        if retry.get(&s.id).map(|t| now < *t).unwrap_or(false) {
            if let Some(prev) = prev_waits.get(&s.id) {
                next_waits.insert(s.id.clone(), prev.clone());
            }
            continue;
        }
        if settings.pause_on_battery && sysinfo::is_on_battery() {
            // Postpone until the machine is back on AC power.
            let mut later = s.clone();
            later.next_run_at = Some((now_local + chrono::Duration::minutes(10)).to_rfc3339());
            let _ = state.db.upsert_schedule(&later);
            retry.insert(s.id.clone(), now + Duration::from_secs(60));
            defer_log.remove(&s.id);
            next_waits.insert(
                s.id.clone(),
                schedule_wait(
                    &s.id,
                    "battery",
                    "running on battery power (schedule postponed)",
                ),
            );
            tracing::info!("Schedule '{}' postponed: running on battery", s.name);
            continue;
        }
        // ---- Pre-run condition checks (mandatory, before enqueueing) ----
        let p = &s.params;
        let idle_mode = s.mode == "idle";
        let require_locked = p.require_locked;
        let busy = {
            let inner = state.inner.lock().unwrap();
            inner.active.is_some() || !inner.queue.is_empty()
        };
        let cpu_backend = effective_cpu_backend(p.backend.as_deref(), &settings.backend);
        let req = sched::RunConditions {
            // Idle-trigger schedules always require the PC to be idle; a locked
            // desktop also counts as idle for them.
            require_idle: p.require_idle || idle_mode,
            min_idle_secs: p.min_idle_minutes.unwrap_or(settings.idle_minutes).max(1) as u64 * 60,
            require_locked: p.require_locked,
            locked_counts_as_idle: idle_mode,
            max_cpu_percent: p.max_cpu_percent,
            min_free_ram_mb: p.min_free_ram_mb,
            max_gpu_percent: if cpu_backend { 0.0 } else { p.max_gpu_percent },
        };
        let gpu_input = if cpu_backend { None } else { gpu_percent };
        let input = condition_input(presence, paused, busy, metrics, settings, gpu_input);
        let late = due_at
            .map(|d| (now_local - d).num_seconds().max(0))
            .unwrap_or(0);
        if let Err(reason) = sched::evaluate_conditions(&req, &input) {
            // Idle-trigger schedules wait for idle/resource conditions
            // indefinitely. A locked-trigger schedule waits for the lock; other
            // schedules retry for a grace window and then skip this occurrence.
            let action = if idle_mode {
                FireAction::Defer
            } else {
                late_fire_action(require_locked, late)
            };
            match action {
                FireAction::Defer => {
                    retry.insert(s.id.clone(), now + Duration::from_secs(SCHEDULE_RETRY_SECS));
                    next_waits.insert(
                        s.id.clone(),
                        schedule_wait(&s.id, defer_reason_key(&reason), &reason),
                    );
                    if should_log_defer(defer_log, &s.id, &reason, now) {
                        tracing::info!(
                            "Schedule '{}' deferred (pre-run condition not met, late {}s): {reason}",
                            s.name,
                            late
                        );
                    } else {
                        tracing::debug!(
                            "Schedule '{}' deferral log suppressed (same reason, late {}s): {reason}",
                            s.name,
                            late
                        );
                    }
                }
                FireAction::Skip => {
                    retry.remove(&s.id);
                    defer_log.remove(&s.id);
                    advance_schedule_state(&mut s, now_local, now_naive);
                    if let Err(e) = state.db.upsert_schedule(&s) {
                        tracing::warn!("Failed to update skipped schedule '{}': {e}", s.name);
                    }
                    tracing::warn!(
                        "Schedule '{}' skipped: pre-run condition not met after {}s grace: {reason}",
                        s.name,
                        late
                    );
                }
            }
            continue;
        }
        retry.remove(&s.id);
        defer_log.remove(&s.id);
        let _ = state.sync_owner();
        match crate::runner::fire_schedule(state, &s, &mut rng) {
            Ok(()) => {
                advance_schedule_state(&mut s, now_local, now_naive);
                if let Err(e) = state.db.upsert_schedule(&s) {
                    tracing::warn!("Failed to update schedule '{}': {e}", s.name);
                }
            }
            Err(FireError::Memory(reason)) => {
                // Memory shortage is transient: defer (and retry) within the
                // late grace window, then skip this occurrence after the grace
                // so the schedule never gets stuck or tight-loops.
                let action = if idle_mode {
                    FireAction::Defer
                } else {
                    memory_fire_action(require_locked, late)
                };
                match action {
                    FireAction::Defer => {
                        retry.insert(s.id.clone(), now + Duration::from_secs(SCHEDULE_RETRY_SECS));
                        next_waits.insert(
                            s.id.clone(),
                            schedule_wait(&s.id, "memory", &reason),
                        );
                        if should_log_defer(defer_log, &s.id, &reason, now) {
                            tracing::info!(
                                "Schedule '{}' deferred (waiting for free memory, late {}s): {reason}",
                                s.name,
                                late
                            );
                        } else {
                            tracing::debug!(
                                "Schedule '{}' memory deferral log suppressed (same reason, late {}s): {reason}",
                                s.name,
                                late
                            );
                        }
                    }
                    FireAction::Skip => {
                        retry.remove(&s.id);
                        defer_log.remove(&s.id);
                        advance_schedule_state(&mut s, now_local, now_naive);
                        if let Err(e) = state.db.upsert_schedule(&s) {
                            tracing::warn!("Failed to update skipped schedule '{}': {e}", s.name);
                        }
                        tracing::warn!(
                            "Schedule '{}' skipped: not enough memory after {}s grace: {reason}",
                            s.name,
                            late
                        );
                    }
                }
            }
            Err(FireError::Other(e)) => {
                // Hard enqueue failure (invalid params, missing model/engine,
                // quiet budget, ...): advance the schedule so it does not
                // tight-loop, and report the failure. Idle schedules have no
                // occurrence to skip, so back off instead of advancing.
                retry.remove(&s.id);
                defer_log.remove(&s.id);
                if idle_mode {
                    s.next_run_at = Some(
                        (now_local + chrono::Duration::seconds(IDLE_SCHEDULE_ERROR_RETRY_SECS))
                            .to_rfc3339(),
                    );
                    if let Err(e2) = state.db.upsert_schedule(&s) {
                        tracing::warn!("Failed to update schedule '{}': {e2}", s.name);
                    }
                    tracing::warn!(
                        "Idle schedule '{}' could not enqueue a job; retrying in {} minutes: {e}",
                        s.name,
                        IDLE_SCHEDULE_ERROR_RETRY_SECS / 60
                    );
                } else {
                    advance_schedule_state(&mut s, now_local, now_naive);
                    if let Err(e2) = state.db.upsert_schedule(&s) {
                        tracing::warn!("Failed to update schedule '{}': {e2}", s.name);
                    }
                    tracing::warn!(
                        "Schedule '{}' could not enqueue a job for this occurrence: {e}",
                        s.name
                    );
                }
            }
        }
    }
    state.inner.lock().unwrap().schedule_waits = next_waits;
}

/// What to do with a due schedule occurrence that cannot run right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FireAction {
    /// Retry after [`SCHEDULE_RETRY_SECS`] without advancing the schedule.
    Defer,
    /// Advance/skip this occurrence (and log it).
    Skip,
}

/// Decide whether a due schedule occurrence that cannot run now is deferred
/// (retry later) or skipped: schedules with `require_locked` wait for the lock
/// event; others defer within the late grace window and skip after it.
fn late_fire_action(require_locked: bool, late_secs: i64) -> FireAction {
    if require_locked || late_secs <= SCHEDULE_LATE_GRACE_SECS {
        FireAction::Defer
    } else {
        FireAction::Skip
    }
}

/// Same grace-window decision for a memory refusal (transient), applied after
/// the pre-run conditions passed.
fn memory_fire_action(require_locked: bool, late_secs: i64) -> FireAction {
    late_fire_action(require_locked, late_secs)
}

/// Stable category for a deferral reason. Volatile details such as the current
/// CPU load, idle seconds or free RAM change between ticks, so they must not
/// defeat the log throttle.
fn defer_reason_key(reason: &str) -> &str {
    if reason.starts_with("desktop is not locked") {
        "locked"
    } else if reason.starts_with("desktop idle") {
        "idle"
    } else if reason.starts_with("GPU load is unavailable") {
        "gpu-unavailable"
    } else if reason.starts_with("GPU load") {
        "gpu"
    } else if reason.starts_with("CPU load") {
        "cpu"
    } else if reason.starts_with("free RAM") {
        "ram"
    } else if reason.starts_with("Not enough memory") {
        "memory"
    } else if reason.starts_with("another generation job") {
        "busy"
    } else if reason.starts_with("running on battery") {
        "battery"
    } else if reason.starts_with("no interactive user") {
        "no-user"
    } else if reason.starts_with("scheduler is paused") {
        "paused"
    } else {
        reason
    }
}

/// Returns `true` when a deferral log for `schedule_id` should be emitted now:
/// the first occurrence, a changed reason category, or any occurrence at least
/// [`SCHEDULE_DEFER_LOG_SECS`] after the previous log are emitted; repeated
/// retry ticks with the same reason category in between are suppressed.
fn should_log_defer(
    last: &mut HashMap<String, (Instant, String)>,
    schedule_id: &str,
    reason: &str,
    now: Instant,
) -> bool {
    let key = defer_reason_key(reason);
    if let Some((at, prev)) = last.get_mut(schedule_id) {
        if prev == key
            && now.saturating_duration_since(*at) < Duration::from_secs(SCHEDULE_DEFER_LOG_SECS)
        {
            return false;
        }
        *at = now;
        prev.clear();
        prev.push_str(key);
        return true;
    }
    last.insert(schedule_id.to_string(), (now, key.to_string()));
    true
}

/// Mark a schedule occurrence as handled: record `last_run_at` and either
/// disable a one-shot schedule or compute its next run.
fn advance_schedule_state(s: &mut Schedule, now_local: DateTime<Local>, now_naive: NaiveDateTime) {
    s.last_run_at = Some(now_local.to_rfc3339());
    if s.mode == "once" {
        s.enabled = false;
        s.next_run_at = None;
    } else if s.mode == "idle" {
        // Stay enabled; wait out the cooldown before the next idle-trigger run.
        s.next_run_at = Some(
            (now_local + chrono::Duration::seconds(IDLE_SCHEDULE_COOLDOWN_SECS as i64))
                .to_rfc3339(),
        );
    } else {
        sched::refresh_next_run(s, now_naive);
    }
}

fn rotate_wallpaper(state: &Arc<AppState>, settings: &Settings) {
    let items = state.db.list_history(&HistoryQuery {
        text: String::new(),
        limit: 500,
        offset: 0,
    });
    if items.is_empty() {
        return;
    }
    let idx = {
        let mut inner = state.inner.lock().unwrap();
        let idx = inner.rotation_index % items.len();
        inner.rotation_index = idx + 1;
        idx
    };
    let item = &items[idx];
    if !Path::new(&item.image_path).is_file() {
        return;
    }
    let target = resolve_wallpaper_target(None, &settings.wallpaper_target);
    tracing::info!(
        "Rotation: applying history image {} ({})",
        item.id,
        target.as_str()
    );
    if target.applies_desktop() {
        state.push_action(WallpaperActionKind::Apply {
            path: item.image_path.clone(),
            monitor_id: settings.wallpaper_monitor.clone(),
            fit: settings.wallpaper_fit.clone(),
        });
    }
    if target.applies_lock() {
        state.push_action(WallpaperActionKind::ApplyLockScreen {
            path: item.image_path.clone(),
        });
    }
}

/// Fallback prompt for idle/lock background jobs when `settings.prompt` is
/// blank (job validation requires a non-empty prompt).
const DEFAULT_BACKGROUND_PROMPT: &str =
    "Beautiful natural landscape, cinematic lighting, ultra detailed photography";

/// Background job triggered by the idle timer (`source = "idle"`) or the
/// desktop lock event (`source = "lock"`). Uses the fixed global
/// `settings.prompt` / `settings.negative_prompt`.
fn fire_trigger_job(
    state: &Arc<AppState>,
    settings: &Settings,
    source: &str,
) -> Result<(), FireError> {
    let prompt = if settings.prompt.trim().is_empty() {
        DEFAULT_BACKGROUND_PROMPT.to_string()
    } else {
        settings.prompt.clone()
    };
    let params = GenerationParams {
        prompt,
        negative_prompt: settings.negative_prompt.clone(),
        model_id: settings.default_model_id.clone(),
        width: settings.width,
        height: settings.height,
        steps: settings.steps,
        cfg_scale: settings.cfg_scale,
        seed: -1,
        sampler: settings.sampler.clone(),
        scheduler: settings.scheduler.clone(),
        backend: None,
        device: None,
        quiet: true,
        auto_apply: settings.apply_after_scheduled,
        wallpaper_target: settings.wallpaper_target.clone(),
        source: source.to_string(),
        schedule_id: None,
        manual: false,
        loras: settings.default_loras.clone(),
        // Background jobs inherit the LoRAs bound to the model in use.
        use_model_loras: true,
        // Background jobs follow the global VAE path (or the model's built-in
        // VAE) and the default auto VAE decode mode.
        vae_path: None,
        vae_decode: VaeDecodeMode::Auto,
        fit_to_desktop: settings.auto_fit_desktop,
        allow_upscale: settings.upscale_to_desktop,
        target_width: 0,
        target_height: 0,
    };
    let check_params = params.clone();
    if let Some(reason) = state.memory_refusal(&check_params) {
        tracing::info!("Background generation ({source}) deferred: {reason}");
        return Err(FireError::Memory(reason));
    }
    match state.enqueue_job(params, -1) {
        Ok(job) => {
            tracing::info!(
                "Background generation ({source}) started: job {} ({})",
                job.id,
                job.params.prompt
            );
            Ok(())
        }
        Err(e) => {
            // Memory may have changed between the pre-check and enqueue (or
            // the GPU->CPU fallback was no longer viable): classify it as a
            // transient memory refusal so the trigger retries later.
            if let Some(reason) = state.memory_refusal(&check_params) {
                tracing::info!("Background generation ({source}) deferred: {reason}");
                return Err(FireError::Memory(reason));
            }
            tracing::warn!("Background generation ({source}) could not be started: {e}");
            Err(FireError::Other(e))
        }
    }
}

/// Unused helper for generating unique names in this module.
#[allow(dead_code)]
fn _unused() -> String {
    new_id()
}

#[cfg(test)]
mod tests {
    use super::*;
    use wallpaper_core::{Schedule, ScheduleParams};

    fn sample_schedule(mode: &str) -> Schedule {
        Schedule {
            id: "sched-1".into(),
            name: "Test".into(),
            mode: mode.into(),
            enabled: true,
            prompt: "schedule prompt".into(),
            negative_prompt: String::new(),
            params: ScheduleParams::default(),
            next_run_at: None,
            last_run_at: None,
            created_at: String::new(),
        }
    }

    #[test]
    fn fire_action_defers_within_grace_and_skips_after_it() {
        // Within the grace window (or for require_locked schedules, which wait
        // for the lock event): defer and retry.
        assert_eq!(late_fire_action(false, 0), FireAction::Defer);
        assert_eq!(
            late_fire_action(false, SCHEDULE_LATE_GRACE_SECS),
            FireAction::Defer
        );
        assert_eq!(
            late_fire_action(true, SCHEDULE_LATE_GRACE_SECS + 1),
            FireAction::Defer
        );
        assert_eq!(late_fire_action(true, 86_400), FireAction::Defer);
        // Past the grace window: skip this occurrence (never tight-loop).
        assert_eq!(
            late_fire_action(false, SCHEDULE_LATE_GRACE_SECS + 1),
            FireAction::Skip
        );
        // Memory refusal uses the same defer/skip decision.
        assert_eq!(memory_fire_action(false, 10), FireAction::Defer);
        assert_eq!(
            memory_fire_action(false, SCHEDULE_LATE_GRACE_SECS + 1),
            FireAction::Skip
        );
        assert_eq!(memory_fire_action(true, 86_400), FireAction::Defer);
        assert_eq!(TRIGGER_MEMORY_RETRY_SECS, 30);
        assert_eq!(SCHEDULE_RETRY_SECS, 30);
        assert_eq!(SCHEDULE_DEFER_LOG_SECS, 300);
    }

    #[test]
    fn defer_log_is_throttled_per_schedule_and_reason() {
        let mut last: HashMap<String, (Instant, String)> = HashMap::new();
        let t0 = Instant::now();
        // First deferral logs immediately.
        assert!(should_log_defer(
            &mut last,
            "s1",
            "desktop is not locked",
            t0
        ));
        // Same reason on the 30s retry ticks stays quiet until the window elapses.
        assert!(!should_log_defer(
            &mut last,
            "s1",
            "desktop is not locked",
            t0 + Duration::from_secs(SCHEDULE_RETRY_SECS)
        ));
        assert!(!should_log_defer(
            &mut last,
            "s1",
            "desktop is not locked",
            t0 + Duration::from_secs(SCHEDULE_DEFER_LOG_SECS - 1)
        ));
        // Another schedule has its own throttle entry.
        assert!(should_log_defer(
            &mut last,
            "s2",
            "desktop is not locked",
            t0 + Duration::from_secs(SCHEDULE_RETRY_SECS)
        ));
        // Once the window elapses the same reason logs again.
        assert!(should_log_defer(
            &mut last,
            "s1",
            "desktop is not locked",
            t0 + Duration::from_secs(SCHEDULE_DEFER_LOG_SECS)
        ));
        // Volatile details do not count as a reason change...
        assert!(should_log_defer(
            &mut last,
            "s2",
            "CPU load 42.5% is above the 30.0% limit",
            t0 + Duration::from_secs(60)
        ));
        assert!(!should_log_defer(
            &mut last,
            "s2",
            "CPU load 51.0% is above the 30.0% limit",
            t0 + Duration::from_secs(90)
        ));
        // ...but switching to another condition logs immediately.
        assert!(should_log_defer(
            &mut last,
            "s2",
            "free RAM 400 MB is below the required 1024 MB",
            t0 + Duration::from_secs(120)
        ));
        // Clearing the entry (schedule ran, advanced or was disabled) resets it.
        last.remove("s2");
        assert!(should_log_defer(
            &mut last,
            "s2",
            "free RAM 350 MB is below the required 1024 MB",
            t0 + Duration::from_secs(150)
        ));
    }

    #[test]
    fn advance_schedule_state_advances_periodic_and_disables_once() {
        let now_local = Local::now();
        let now_naive = now_local.naive_local();
        // Periodic schedule gets a new next_run_at and keeps enabled.
        let mut periodic = sample_schedule("daily");
        periodic.params.time = "09:30".into();
        advance_schedule_state(&mut periodic, now_local, now_naive);
        assert!(periodic.enabled);
        assert!(periodic.last_run_at.is_some());
        assert!(periodic.next_run_at.is_some());
        // One-shot schedule is disabled and cleared.
        let mut once = sample_schedule("once");
        once.next_run_at = Some(now_local.to_rfc3339());
        advance_schedule_state(&mut once, now_local, now_naive);
        assert!(!once.enabled);
        assert!(once.next_run_at.is_none());
        assert!(once.last_run_at.is_some());
        // Idle-trigger schedule stays enabled and waits out the cooldown.
        let mut idle = sample_schedule("idle");
        advance_schedule_state(&mut idle, now_local, now_naive);
        assert!(idle.enabled);
        assert!(idle.last_run_at.is_some());
        let next = DateTime::parse_from_rfc3339(idle.next_run_at.as_deref().unwrap()).unwrap();
        let delta = next.signed_duration_since(now_local).num_seconds();
        assert!(
            delta >= IDLE_SCHEDULE_COOLDOWN_SECS as i64 - 2
                && delta <= IDLE_SCHEDULE_COOLDOWN_SECS as i64 + 2,
            "unexpected idle cooldown: {delta}s"
        );
    }

    #[test]
    fn cpu_backend_detection_uses_override_then_global() {
        assert!(effective_cpu_backend(Some("cpu"), "auto"));
        assert!(effective_cpu_backend(Some(" CPU "), "cuda"));
        assert!(!effective_cpu_backend(Some("cuda"), "cpu"));
        assert!(!effective_cpu_backend(Some("vulkan"), "cpu"));
        assert!(effective_cpu_backend(None, "cpu"));
        assert!(effective_cpu_backend(Some(""), "cpu"));
        assert!(effective_cpu_backend(Some("   "), "cpu"));
        assert!(!effective_cpu_backend(None, "auto"));
        assert!(!effective_cpu_backend(None, "cuda"));
    }

    #[test]
    fn external_cpu_subtracts_normalized_worker_share() {
        // Both inputs are percent of total machine CPU capacity.
        assert!((external_cpu_percent(60.0, 8, 25.0) - 35.0).abs() < 1e-4);
        assert!((external_cpu_percent(55.5, 4, 0.0) - 55.5).abs() < 1e-4);
        // Worker usage above system load never produces negative external load.
        assert_eq!(external_cpu_percent(30.0, 8, 50.0), 0.0);
        assert_eq!(external_cpu_percent(100.0, 1, 100.0), 0.0);
        // A per-core sum (>100) is normalized by the logical CPU count.
        assert!((external_cpu_percent(80.0, 8, 400.0) - 30.0).abs() < 1e-4);
        // Non-finite values are sanitized instead of manufacturing pressure.
        assert_eq!(external_cpu_percent(f32::NAN, 8, 10.0), 0.0);
        assert_eq!(external_cpu_percent(50.0, 8, f32::NAN), 50.0);
        assert_eq!(external_cpu_percent(50.0, 0, 10.0), 40.0);
    }

    #[test]
    fn gpu_defer_reasons_map_to_stable_keys() {
        assert_eq!(defer_reason_key("GPU load is unavailable"), "gpu-unavailable");
        assert_eq!(
            defer_reason_key("GPU load 85.0% is above the 50.0% limit"),
            "gpu"
        );
        assert_eq!(defer_reason_key("GPU load 12.0% is above the 5.0% limit"), "gpu");
        assert_eq!(
            defer_reason_key("CPU load 42.5% is above the 30.0% limit"),
            "cpu"
        );
    }

    #[test]
    fn soft_pressure_ignores_cpu_backend_gpu_and_unavailable_readings() {
        let base = PressureSignals {
            external_cpu_percent: Some(10.0),
            max_cpu_percent: 35.0,
            external_gpu_percent: Some(10.0),
            max_gpu_percent: 35.0,
            gpu_applicable: true,
            avail_ram_mb: 4096,
            min_free_ram_mb: 1024,
            ..Default::default()
        };
        assert!(soft_pressure_reasons(&base).is_empty());

        // CPU backend ignores the GPU threshold entirely.
        let mut s = base.clone();
        s.gpu_applicable = false;
        s.external_gpu_percent = Some(99.0);
        assert!(soft_pressure_reasons(&s).is_empty());

        // Unavailable external GPU / CPU readings cannot produce pressure.
        let mut s = base.clone();
        s.external_gpu_percent = None;
        s.external_cpu_percent = None;
        assert!(soft_pressure_reasons(&s).is_empty());

        // Thresholds of 0 disable the respective checks.
        let mut s = base.clone();
        s.external_cpu_percent = Some(99.0);
        s.max_cpu_percent = 0.0;
        s.external_gpu_percent = Some(99.0);
        s.max_gpu_percent = 0.0;
        s.avail_ram_mb = 1;
        s.min_free_ram_mb = 0;
        assert!(soft_pressure_reasons(&s).is_empty());
    }

    #[test]
    fn soft_pressure_lists_each_active_reason() {
        let s = PressureSignals {
            user_active: true,
            scheduler_paused: true,
            on_battery_pause: true,
            external_cpu_percent: Some(50.0),
            max_cpu_percent: 35.0,
            external_gpu_percent: Some(60.0),
            max_gpu_percent: 35.0,
            gpu_applicable: true,
            avail_ram_mb: 800,
            min_free_ram_mb: 1024,
        };
        let reasons = soft_pressure_reasons(&s);
        assert_eq!(
            reasons,
            vec![
                "user-active",
                "scheduler-paused",
                "battery",
                "external-cpu",
                "external-gpu",
                "low-ram"
            ]
        );
        // Exactly at the threshold is not "over" / "below".
        let at_limit = PressureSignals {
            user_active: false,
            scheduler_paused: false,
            on_battery_pause: false,
            external_cpu_percent: Some(35.0),
            max_cpu_percent: 35.0,
            external_gpu_percent: Some(35.0),
            max_gpu_percent: 35.0,
            gpu_applicable: true,
            avail_ram_mb: 1024,
            min_free_ram_mb: 1024,
        };
        assert!(soft_pressure_reasons(&at_limit).is_empty());
    }

    #[test]
    fn preempt_only_eligible_for_running_background_jobs() {
        assert!(preempt_eligible(&JobStatus::Running, true, "sampling"));
        assert!(preempt_eligible(&JobStatus::Running, true, "paused"));
        assert!(preempt_eligible(&JobStatus::Running, true, "loading"));
        // Manual jobs are never preempted.
        assert!(!preempt_eligible(&JobStatus::Running, false, "sampling"));
        // Already cancelling jobs are skipped.
        assert!(!preempt_eligible(&JobStatus::Running, true, "cancelling"));
        // Only Running jobs are acted on.
        assert!(!preempt_eligible(&JobStatus::Queued, true, "loading"));
        assert!(!preempt_eligible(&JobStatus::Completed, true, "sampling"));
    }

    #[test]
    fn preempt_controller_pauses_after_two_pressure_ticks_without_duplicates() {
        let mut c = PreemptController::default();
        // One pressure tick is not enough.
        assert_eq!(c.observe("job-1", "sampling", true, None), None);
        // Clear tick resets the pause streak.
        assert_eq!(c.observe("job-1", "sampling", false, None), None);
        assert_eq!(c.observe("job-1", "sampling", true, None), None);
        // Second consecutive pressure tick sends Pause once.
        assert_eq!(
            c.observe("job-1", "sampling", true, None),
            Some(PreemptAction::Pause {
                job_id: "job-1".into()
            })
        );
        // The next tick is suppressed (no spam every tick) while the runner
        // has time to apply the Pause command.
        assert_eq!(c.observe("job-1", "sampling", true, None), None);
    }

    #[test]
    fn preempt_pause_rearms_after_retry_window_while_stage_still_running() {
        let mut c = PreemptController::default();
        // Reach the pause emission: tick 2 of pressure.
        assert_eq!(c.observe("job-1", "sampling", true, None), None);
        assert_eq!(
            c.observe("job-1", "sampling", true, None),
            Some(PreemptAction::Pause {
                job_id: "job-1".into()
            })
        );
        // Runner failed to suspend (stage still "sampling"): retry after the
        // bounded window (~10s = 2 ticks), not every tick and not never.
        assert_eq!(c.observe("job-1", "sampling", true, None), None);
        assert_eq!(
            c.observe("job-1", "sampling", true, None),
            Some(PreemptAction::Pause {
                job_id: "job-1".into()
            })
        );
        // Retry window repeats if the command is still ignored.
        assert_eq!(c.observe("job-1", "sampling", true, None), None);
        assert_eq!(
            c.observe("job-1", "sampling", true, None),
            Some(PreemptAction::Pause {
                job_id: "job-1".into()
            })
        );
        // Once the runner actually pauses the job, no further Pause commands
        // are emitted while it stays paused.
        assert_eq!(c.observe("job-1", "paused", true, None), None);
        assert_eq!(c.observe("job-1", "paused", true, None), None);
        // Pressure clearing while still running resets the retry state, so a
        // later pressure episode again needs two fresh ticks.
        c.reset();
        assert_eq!(c.observe("job-1", "sampling", true, None), None);
        assert_eq!(
            c.observe("job-1", "sampling", true, None),
            Some(PreemptAction::Pause {
                job_id: "job-1".into()
            })
        );
        assert_eq!(c.observe("job-1", "sampling", false, None), None);
        assert_eq!(c.observe("job-1", "sampling", true, None), None);
        assert_eq!(
            c.observe("job-1", "sampling", true, None),
            Some(PreemptAction::Pause {
                job_id: "job-1".into()
            })
        );
    }

    #[test]
    fn preempt_controller_resumes_after_two_clear_ticks_and_handles_stage_changes() {
        let mut c = PreemptController::default();
        assert_eq!(c.observe("job-1", "sampling", true, None), None);
        assert_eq!(
            c.observe("job-1", "sampling", true, None),
            Some(PreemptAction::Pause {
                job_id: "job-1".into()
            })
        );
        // Runner applied the pause: stage changes to "paused".
        assert_eq!(c.observe("job-1", "paused", true, None), None);
        // Still under pressure: stays paused.
        assert_eq!(c.observe("job-1", "paused", true, None), None);
        // One clear tick is not enough; a pressure tick resets the resume streak.
        assert_eq!(c.observe("job-1", "paused", false, None), None);
        assert_eq!(c.observe("job-1", "paused", true, None), None);
        assert_eq!(c.observe("job-1", "paused", false, None), None);
        assert_eq!(
            c.observe("job-1", "paused", false, None),
            Some(PreemptAction::Resume {
                job_id: "job-1".into()
            })
        );
        // No duplicate Resume while the runner resumes the same generation.
        assert_eq!(c.observe("job-1", "paused", false, None), None);
        // Stage change back to sampling resets streaks; pressure needs 2 ticks again.
        assert_eq!(c.observe("job-1", "sampling", true, None), None);
        assert_eq!(
            c.observe("job-1", "sampling", true, None),
            Some(PreemptAction::Pause {
                job_id: "job-1".into()
            })
        );
    }

    #[test]
    fn preempt_controller_cancels_immediately_and_once_per_job() {
        let mut c = PreemptController::default();
        let reason = "critical free RAM: 200 MB available, below the 512 MB critical threshold";
        // Critical shortage cancels on the first tick, even when paused.
        assert_eq!(
            c.observe("job-1", "paused", false, Some(reason)),
            Some(PreemptAction::Cancel {
                job_id: "job-1".into(),
                reason: reason.into(),
            })
        );
        // No repeated cancel on subsequent ticks.
        assert_eq!(c.observe("job-1", "paused", false, Some(reason)), None);
        assert_eq!(c.observe("job-1", "sampling", true, Some(reason)), None);
        // A new job gets a fresh controller state.
        assert_eq!(
            c.observe("job-2", "sampling", false, Some(reason)),
            Some(PreemptAction::Cancel {
                job_id: "job-2".into(),
                reason: reason.into(),
            })
        );
    }

    #[test]
    fn preempt_controller_resets_when_job_changes_or_controller_resets() {
        let mut c = PreemptController::default();
        assert_eq!(c.observe("job-1", "sampling", true, None), None);
        // Switching jobs resets the pause streak.
        assert_eq!(c.observe("job-2", "sampling", true, None), None);
        assert_eq!(
            c.observe("job-2", "sampling", true, None),
            Some(PreemptAction::Pause {
                job_id: "job-2".into()
            })
        );
        // Reset (e.g. active job disappeared / became manual) starts fresh.
        c.reset();
        assert_eq!(c.observe("job-2", "sampling", true, None), None);
        assert_eq!(
            c.observe("job-2", "sampling", true, None),
            Some(PreemptAction::Pause {
                job_id: "job-2".into()
            })
        );
    }

    #[test]
    fn preempt_user_active_uses_presence_idle_not_system_idle() {
        // Active user: signed in, unlocked, presence idle below away window.
        assert!(preempt_user_active(true, true, false, 0, 5));
        assert!(preempt_user_active(true, true, false, 299, 5));
        // At/after the away window the user is not active.
        assert!(!preempt_user_active(true, true, false, 300, 5));
        assert!(!preempt_user_active(true, true, false, 3600, 5));
        // Locked desktop, nobody signed in, or the setting disabled.
        assert!(!preempt_user_active(true, true, true, 0, 5));
        assert!(!preempt_user_active(true, false, false, 0, 5));
        assert!(!preempt_user_active(false, true, false, 0, 5));
    }

    #[test]
    fn auto_trigger_gpu_handles_unavailable_and_cpu_fail_open() {
        // Unavailable GPU reading passes/skips automatic lock/idle checks.
        assert_eq!(auto_trigger_gpu_threshold(20.0, false, None), 0.0);
        assert!(auto_trigger_gpu_ok(20.0, false, None));
        // Available reading is enforced when threshold is positive.
        assert_eq!(auto_trigger_gpu_threshold(20.0, false, Some(10.0)), 20.0);
        assert!(auto_trigger_gpu_ok(20.0, false, Some(20.0)));
        assert!(!auto_trigger_gpu_ok(20.0, false, Some(20.5)));
        // CPU backend disables the GPU check entirely.
        assert_eq!(auto_trigger_gpu_threshold(20.0, true, Some(99.0)), 0.0);
        assert!(auto_trigger_gpu_ok(20.0, true, Some(99.0)));
        // Threshold 0 disables the check even with a high reading.
        assert_eq!(auto_trigger_gpu_threshold(0.0, false, Some(99.0)), 0.0);
        assert!(auto_trigger_gpu_ok(0.0, false, Some(99.0)));
    }

    #[test]
    fn paused_job_resume_guard_resumes_once_when_ineligible_and_rearms() {
        let mut g = PausedJobResumeGuard::default();
        // Paused background job no longer eligible (e.g. preemption disabled):
        // Resume is returned once, not repeated every tick.
        assert_eq!(g.observe(Some("job-1"), true, true), Some("job-1".into()));
        assert_eq!(g.observe(Some("job-1"), true, true), None);
        // Still paused but eligible again (normal controller handles it): no
        // forced Resume; if it later becomes ineligible it is resumed once.
        assert_eq!(g.observe(Some("job-1"), true, false), None);
        assert_eq!(g.observe(Some("job-1"), true, true), Some("job-1".into()));
        // Stage leaves "paused" (resumed/running): guard re-arms for a future pause.
        assert_eq!(g.observe(Some("job-1"), false, false), None);
        assert_eq!(g.observe(Some("job-1"), true, true), Some("job-1".into()));
        // A different job gets its own forced Resume.
        assert_eq!(g.observe(Some("job-2"), true, true), Some("job-2".into()));
        assert_eq!(g.observe(Some("job-2"), true, true), None);
        // Job finishes: state clears, so a later job with the same id resumes.
        assert_eq!(g.observe(None, false, false), None);
        assert_eq!(g.observe(Some("job-2"), true, true), Some("job-2".into()));
        // mark_sent suppresses a forced Resume (e.g. controller just sent one).
        let mut g2 = PausedJobResumeGuard::default();
        assert_eq!(g2.observe(Some("job-3"), true, false), None);
        g2.mark_sent();
        assert_eq!(g2.observe(Some("job-3"), true, true), None);
    }

    #[test]
    fn user_override_bypasses_only_wait_conditions_but_keeps_resource_limits() {
        let mut pressured = PressureSignals {
            user_active: true,
            scheduler_paused: true,
            on_battery_pause: true,
            external_cpu_percent: Some(95.0),
            max_cpu_percent: 50.0,
            external_gpu_percent: Some(95.0),
            max_gpu_percent: 50.0,
            gpu_applicable: true,
            avail_ram_mb: 600,
            min_free_ram_mb: 1024,
        };
        let all = soft_pressure_reasons(&pressured);
        assert_eq!(
            all,
            vec![
                "user-active",
                "scheduler-paused",
                "battery",
                "external-cpu",
                "external-gpu",
                "low-ram"
            ]
        );
        // Without an override all soft conditions pause the job.
        assert_eq!(preemption_soft_reasons(&pressured, false), all);
        // "Continue anyway" bypasses wait conditions, but PC resources remain.
        assert_eq!(
            preemption_soft_reasons(&pressured, true),
            vec!["external-cpu", "external-gpu", "low-ram"]
        );
        // With resources healthy, the override leaves no pressure at all.
        pressured.external_cpu_percent = Some(5.0);
        pressured.external_gpu_percent = Some(5.0);
        pressured.avail_ram_mb = 4096;
        assert!(preemption_soft_reasons(&pressured, false).contains(&"user-active"));
        assert!(preemption_soft_reasons(&pressured, true).is_empty());

        // Hard resource safety: critical free RAM still cancels an override job.
        let mut c = PreemptController::default();
        let critical = "critical free RAM: 200 MB available, below the 512 MB critical threshold";
        assert_eq!(
            c.observe("job-1", "sampling", false, Some(critical)),
            Some(PreemptAction::Cancel {
                job_id: "job-1".into(),
                reason: critical.into(),
            })
        );
    }
}
