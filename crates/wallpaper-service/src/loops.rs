//! Periodic background work: schedule firing, wallpaper rotation and idle
//! (smart resource) generation.

use crate::state::{new_id, AppState};
use chrono::{DateTime, Local};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use wallpaper_core::*;
use wallpaper_scheduler as sched;

pub async fn run_background_loops(state: Arc<AppState>) {
    let mut last_sched_tick = Instant::now() - Duration::from_secs(60);
    let mut last_metrics = Instant::now() - Duration::from_secs(60);
    let mut rotation_anchor = Instant::now();
    let mut idle_since: Option<Instant> = None;
    let mut idle_next_allowed = Instant::now();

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
            tick_schedules(&state, &settings, paused, presence.has_user);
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

        // ---- idle / smart resource generation ----
        if last_metrics.elapsed() >= Duration::from_secs(5) {
            last_metrics = Instant::now();
            let m = state.sys.lock().unwrap().sample();
            let battery_ok = !(settings.pause_on_battery && m.on_battery);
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
                && m.cpu_percent <= settings.idle_cpu_below
                && m.avail_ram_mb >= settings.idle_min_free_ram_mb;
            if conditions {
                let since = *idle_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= Duration::from_secs(30) {
                    idle_since = None;
                    idle_next_allowed = Instant::now() + Duration::from_secs(30 * 60);
                    fire_idle_job(&state, &settings);
                }
            } else {
                idle_since = None;
            }
        }
    }
}

fn tick_schedules(state: &Arc<AppState>, settings: &Settings, paused: bool, has_user: bool) {
    let now_local = Local::now();
    let now_naive = now_local.naive_local();
    let schedules = state.db.list_schedules();
    if schedules.is_empty() {
        return;
    }
    if !has_user {
        // Nobody is signed in to the interactive desktop: the scheduler must
        // not generate wallpapers for a user who is not there.
        return;
    }
    let mut rng = rand::thread_rng();
    for mut s in schedules {
        if !s.enabled {
            continue;
        }
        if s.next_run_at.is_none() && s.mode != "once" {
            sched::refresh_next_run(&mut s, now_naive);
            let _ = state.db.upsert_schedule(&s);
            continue;
        }
        let due = s
            .next_run_at
            .as_deref()
            .and_then(|t| DateTime::parse_from_rfc3339(t).ok())
            .map(|d| d.with_timezone(&Local) <= now_local)
            .unwrap_or(false);
        if !due {
            continue;
        }
        if settings.pause_on_battery && sysinfo::is_on_battery() {
            // Postpone until the machine is back on AC power.
            let mut later = s.clone();
            later.next_run_at = Some((now_local + chrono::Duration::minutes(10)).to_rfc3339());
            let _ = state.db.upsert_schedule(&later);
            tracing::info!("Schedule '{}' postponed: running on battery", s.name);
            continue;
        }
        if paused {
            continue;
        }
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
    tracing::info!("Rotation: applying history image {}", item.id);
    state.push_action(WallpaperActionKind::Apply {
        path: item.image_path.clone(),
        monitor_id: settings.wallpaper_monitor.clone(),
        fit: settings.wallpaper_fit.clone(),
    });
}

fn fire_idle_job(state: &Arc<AppState>, settings: &Settings) {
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
        source: "idle".into(),
        schedule_id: None,
    };
    match state.enqueue_job(params, -1) {
        Ok(job) => tracing::info!("Idle generation started: job {} ({})", job.id, job.params.prompt),
        Err(e) => tracing::debug!("Idle generation skipped: {e}"),
    }
}

/// Unused helper for generating unique names in this module.
#[allow(dead_code)]
fn _unused() -> String {
    new_id()
}
