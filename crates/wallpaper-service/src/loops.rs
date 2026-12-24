//! Periodic background work: schedule firing, wallpaper rotation and idle /
//! lock-triggered (background) generation.
//!
//! Every background job is gated by explicit pre-run conditions evaluated
//! before anything is enqueued: an interactive user must be signed in, the
//! scheduler must not be paused, the worker must be free, the battery policy
//! must allow it and any per-schedule / per-trigger CPU, RAM, idle or lock
//! checks must pass.

use crate::state::{new_id, AppState, Presence};
use chrono::{DateTime, Local};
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
/// Cooldown between lock-triggered generations.
const LOCK_COOLDOWN_SECS: u64 = 5 * 60;

pub async fn run_background_loops(state: Arc<AppState>) {
    let mut last_sched_tick = Instant::now() - Duration::from_secs(60);
    let mut last_library_scan = Instant::now();
    let mut rotation_anchor = Instant::now();
    let mut idle_since: Option<Instant> = None;
    let mut idle_next_allowed = Instant::now();
    let mut lock_next_allowed = Instant::now();
    let mut lock_pending = false;
    let mut was_locked = false;
    let mut sched_retry: HashMap<String, Instant> = HashMap::new();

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
        }
        if locked_now && !was_locked && settings.lock_generation_enabled {
            if Instant::now() >= lock_next_allowed {
                lock_pending = true;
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
            let req = sched::RunConditions {
                max_cpu_percent: settings.idle_cpu_below,
                min_free_ram_mb: settings.idle_min_free_ram_mb,
                ..Default::default()
            };
            let input = condition_input(&presence, paused, busy, &metrics, &settings);
            match sched::evaluate_conditions(&req, &input) {
                Ok(()) => {
                    lock_pending = false;
                    lock_next_allowed = Instant::now() + Duration::from_secs(LOCK_COOLDOWN_SECS);
                    fire_trigger_job(&state, &settings, "lock");
                }
                Err(reason) => {
                    tracing::debug!("Lock-triggered generation deferred: {reason}");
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
                    idle_since = None;
                    idle_next_allowed = Instant::now() + Duration::from_secs(30 * 60);
                    fire_trigger_job(&state, &settings, "idle");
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
) {
    let now_local = Local::now();
    let now_naive = now_local.naive_local();
    let schedules = state.db.list_schedules();
    if schedules.is_empty() {
        return;
    }
    if !presence.has_user {
        // Nobody is signed in to the interactive desktop: the scheduler must
        // not generate wallpapers for a user who is not there.
        retry.clear();
        return;
    }
    let mut rng = rand::thread_rng();
    for mut s in schedules {
        if !s.enabled {
            retry.remove(&s.id);
            continue;
        }
        if s.next_run_at.is_none() && s.mode != "once" {
            sched::refresh_next_run(&mut s, now_naive);
            let _ = state.db.upsert_schedule(&s);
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
            tracing::info!("Schedule '{}' postponed: running on battery", s.name);
            continue;
        }
        // ---- Pre-run condition checks (mandatory, before enqueueing) ----
        let p = &s.params;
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
        if let Err(reason) = sched::evaluate_conditions(&req, &input) {
            let late = due_at
                .map(|d| (now_local - d).num_seconds().max(0))
                .unwrap_or(0);
            // A locked-trigger schedule waits for the lock; other schedules
            // retry for a grace window and then skip this occurrence.
            if p.require_locked || late <= SCHEDULE_LATE_GRACE_SECS {
                retry.insert(s.id.clone(), now + Duration::from_secs(SCHEDULE_RETRY_SECS));
                tracing::info!(
                    "Schedule '{}' deferred (pre-run condition not met, late {}s): {reason}",
                    s.name,
                    late
                );
            } else {
                retry.remove(&s.id);
                s.last_run_at = Some(now_local.to_rfc3339());
                if s.mode == "once" {
                    s.enabled = false;
                    s.next_run_at = None;
                } else {
                    sched::refresh_next_run(&mut s, now_naive);
                }
                if let Err(e) = state.db.upsert_schedule(&s) {
                    tracing::warn!("Failed to update skipped schedule '{}': {e}", s.name);
                }
                tracing::warn!(
                    "Schedule '{}' skipped: pre-run condition not met after {}s grace: {reason}",
                    s.name,
                    late
                );
            }
            continue;
        }
        retry.remove(&s.id);
        let _ = state.sync_owner();
        s.last_run_at = Some(now_local.to_rfc3339());
        if s.mode == "once" {
            s.enabled = false;
            s.next_run_at = None;
        } else {
            sched::refresh_next_run(&mut s, now_naive);
        }
        if let Err(e) = state.db.upsert_schedule(&s) {
            tracing::warn!("Failed to update schedule '{}': {e}", s.name);
        }
        crate::runner::fire_schedule(state, &s, &mut rng);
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

/// Background job triggered by the idle timer (`source = "idle"`) or the
/// desktop lock event (`source = "lock"`).
fn fire_trigger_job(state: &Arc<AppState>, settings: &Settings, source: &str) {
    let mut rng = rand::thread_rng();
    let prompt = sched::random_prompt(
        &settings.random_categories,
        &settings.random_custom_prompts,
        &mut rng,
    );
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
    match state.enqueue_job(params, -1) {
        Ok(job) => tracing::info!(
            "Background generation ({source}) started: job {} ({})",
            job.id,
            job.params.prompt
        ),
        Err(e) => tracing::debug!("Background generation ({source}) skipped: {e}"),
    }
}

/// Unused helper for generating unique names in this module.
#[allow(dead_code)]
fn _unused() -> String {
    new_id()
}
