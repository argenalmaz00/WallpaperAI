//! Periodic background work: schedule firing, wallpaper rotation and idle /
//! lock-triggered (background) generation.
//!
//! Every background job is gated by explicit pre-run conditions evaluated
//! before anything is enqueued: an interactive user must be signed in, the
//! scheduler must not be paused, the worker must be free, the battery policy
//! must allow it and any per-schedule / per-trigger CPU, RAM, idle or lock
//! checks must pass.

use crate::runner::FireError;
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
/// Minimum interval between repeated deferral log lines for the same schedule
/// and deferral reason category. The schedule is still re-checked every
/// [`SCHEDULE_RETRY_SECS`]; only the log output is throttled.
const SCHEDULE_DEFER_LOG_SECS: u64 = 5 * 60;
/// Cooldown between lock-triggered generations.
const LOCK_COOLDOWN_SECS: u64 = 5 * 60;
/// Backoff before re-evaluating a lock-triggered generation that was deferred
/// because of insufficient memory (the 5-minute cooldown is not consumed).
const TRIGGER_MEMORY_RETRY_SECS: u64 = 30;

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
        // CPU/RAM/battery sampling is blocking; keep it off the async workers.
        let sys_state = state.clone();
        let metrics = tokio::task::spawn_blocking(move || sys_state.sys.lock().unwrap().sample())
            .await
            .unwrap_or_default();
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
                let req = sched::RunConditions {
                    max_cpu_percent: settings.idle_cpu_below,
                    min_free_ram_mb: settings.idle_min_free_ram_mb,
                    ..Default::default()
                };
                let input = condition_input(&presence, paused, busy, &metrics, &settings);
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
            let conditions = settings.idle_generation_enabled
                && presence.has_user
                && !paused
                && !busy
                && battery_ok
                && Instant::now() >= idle_next_allowed
                && idle_secs >= settings.idle_minutes as u64 * 60
                && metrics.cpu_percent <= settings.idle_cpu_below
                && metrics.avail_ram_mb >= settings.idle_min_free_ram_mb;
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
    }
}

fn condition_input(
    presence: &Presence,
    paused: bool,
    busy: bool,
    metrics: &SystemMetrics,
    settings: &Settings,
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
    }
}

fn tick_schedules(
    state: &Arc<AppState>,
    settings: &Settings,
    paused: bool,
    presence: &Presence,
    metrics: &SystemMetrics,
    retry: &mut HashMap<String, Instant>,
    defer_log: &mut HashMap<String, (Instant, String)>,
) {
    let now_local = Local::now();
    let now_naive = now_local.naive_local();
    let schedules = state.db.list_schedules();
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
        let due_at = s
            .next_run_at
            .as_deref()
            .and_then(|t| DateTime::parse_from_rfc3339(t).ok())
            .map(|d| d.with_timezone(&Local));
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
            continue;
        }
        if settings.pause_on_battery && sysinfo::is_on_battery() {
            // Postpone until the machine is back on AC power.
            let mut later = s.clone();
            later.next_run_at = Some((now_local + chrono::Duration::minutes(10)).to_rfc3339());
            let _ = state.db.upsert_schedule(&later);
            retry.insert(s.id.clone(), now + Duration::from_secs(60));
            defer_log.remove(&s.id);
            tracing::info!("Schedule '{}' postponed: running on battery", s.name);
            continue;
        }
        // ---- Pre-run condition checks (mandatory, before enqueueing) ----
        let p = &s.params;
        let require_locked = p.require_locked;
        let busy = {
            let inner = state.inner.lock().unwrap();
            inner.active.is_some() || !inner.queue.is_empty()
        };
        let req = sched::RunConditions {
            require_idle: p.require_idle,
            min_idle_secs: p.min_idle_minutes.unwrap_or(settings.idle_minutes).max(1) as u64 * 60,
            require_locked: p.require_locked,
            max_cpu_percent: p.max_cpu_percent,
            min_free_ram_mb: p.min_free_ram_mb,
        };
        let input = condition_input(presence, paused, busy, metrics, settings);
        let late = due_at
            .map(|d| (now_local - d).num_seconds().max(0))
            .unwrap_or(0);
        if let Err(reason) = sched::evaluate_conditions(&req, &input) {
            // A locked-trigger schedule waits for the lock; other schedules
            // retry for a grace window and then skip this occurrence.
            match late_fire_action(require_locked, late) {
                FireAction::Defer => {
                    retry.insert(s.id.clone(), now + Duration::from_secs(SCHEDULE_RETRY_SECS));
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
                match memory_fire_action(require_locked, late) {
                    FireAction::Defer => {
                        retry.insert(s.id.clone(), now + Duration::from_secs(SCHEDULE_RETRY_SECS));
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
                // tight-loop, and report the failure.
                retry.remove(&s.id);
                defer_log.remove(&s.id);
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
        loras: settings.default_loras.clone(),
        // Background jobs inherit the LoRAs bound to the model in use.
        use_model_loras: true,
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
    }
}
