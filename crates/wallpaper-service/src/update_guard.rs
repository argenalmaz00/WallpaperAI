//! Install-time guard for application updates (Settings -> About).
//!
//! Installing a new build replaces the GUI/service binaries and restarts the
//! service, so it must not race with generation work: no active (running or
//! paused) job, no queued jobs, and no enabled schedule that is due or will
//! run within the next [`UPDATE_INSTALL_BLOCK_MINUTES`] minutes. The predicate
//! is pure so the rules are unit-tested; `AppState::update_install_guard`
//! evaluates it under the state lock and optionally acquires the install lock
//! that blocks new jobs until the installer takes over.

use chrono::{DateTime, Duration, Local};
use wallpaper_core::{Schedule, UpdateInstallGuard, UPDATE_INSTALL_BLOCK_MINUTES};

fn blocked(reason: &str, minutes: Option<u32>, detail: impl Into<String>) -> UpdateInstallGuard {
    UpdateInstallGuard {
        allowed: false,
        reason: reason.to_string(),
        minutes_until_run: minutes,
        detail: detail.into(),
    }
}

/// Decide whether installing an update is allowed at `now`.
///
/// - `active`: a job is running or paused (background preemption).
/// - `queued`: number of jobs waiting in the queue.
/// - `schedules`: persisted schedules (disabled ones are ignored).
pub fn evaluate_update_install_guard(
    active: bool,
    queued: usize,
    schedules: &[Schedule],
    now: DateTime<Local>,
) -> UpdateInstallGuard {
    if active {
        return blocked("generation", None, "");
    }
    if queued > 0 {
        return blocked("queue", None, queued.to_string());
    }

    let window_end = now + Duration::minutes(UPDATE_INSTALL_BLOCK_MINUTES);
    let mut nearest: Option<(DateTime<Local>, String)> = None;
    let mut missing: Option<String> = None;
    let mut idle: Option<String> = None;

    for s in schedules.iter().filter(|s| s.enabled) {
        let raw = s
            .next_run_at
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty());
        let parsed = raw
            .and_then(|t| DateTime::parse_from_rfc3339(t).ok())
            .map(|d| d.with_timezone(&Local));
        match parsed {
            Some(dt) => {
                if dt <= window_end {
                    let better = nearest
                        .as_ref()
                        .map(|(best, _)| dt < *best)
                        .unwrap_or(true);
                    if better {
                        nearest = Some((dt, s.name.clone()));
                    }
                }
            }
            None => {
                // No usable next run: be conservative. Completed one-shot
                // schedules are disabled by the scheduler and cannot fire; an
                // enabled idle schedule may fire as soon as the PC is idle;
                // any other mode gets a fresh next run on the next scheduler
                // tick and is treated as due immediately.
                if raw.is_none() && s.mode == "once" {
                    continue;
                }
                if raw.is_none() && s.mode == "idle" {
                    if idle.is_none() {
                        idle = Some(s.name.clone());
                    }
                } else if missing.is_none() {
                    missing = Some(s.name.clone());
                }
            }
        }
    }

    if let Some((dt, name)) = nearest {
        let secs = (dt - now).num_seconds();
        let minutes = if secs <= 0 { 0 } else { ((secs + 59) / 60) as u32 };
        return blocked("schedule", Some(minutes), name);
    }
    if let Some(name) = missing {
        return blocked("schedule", Some(0), name);
    }
    if let Some(name) = idle {
        return blocked("schedule_idle", None, name);
    }
    UpdateInstallGuard::allow()
}

#[cfg(test)]
mod tests {
    use super::*;
    use wallpaper_core::ScheduleParams;

    fn schedule(name: &str, mode: &str, enabled: bool, next: Option<String>) -> Schedule {
        Schedule {
            id: format!("id-{name}"),
            name: name.into(),
            mode: mode.into(),
            enabled,
            prompt: "prompt".into(),
            negative_prompt: String::new(),
            params: ScheduleParams::default(),
            next_run_at: next,
            last_run_at: None,
            created_at: String::new(),
        }
    }

    fn at(now: DateTime<Local>, minutes: i64) -> Option<String> {
        Some((now + Duration::minutes(minutes)).to_rfc3339())
    }

    #[test]
    fn allowed_when_idle_without_schedules() {
        let now = Local::now();
        let g = evaluate_update_install_guard(false, 0, &[], now);
        assert!(g.allowed);
        assert_eq!(g.reason, "");
    }

    #[test]
    fn active_job_blocks_install() {
        let now = Local::now();
        let g = evaluate_update_install_guard(true, 0, &[], now);
        assert!(!g.allowed);
        assert_eq!(g.reason, "generation");
    }

    #[test]
    fn queued_jobs_block_install() {
        let now = Local::now();
        let g = evaluate_update_install_guard(false, 2, &[], now);
        assert!(!g.allowed);
        assert_eq!(g.reason, "queue");
        assert_eq!(g.detail, "2");
    }

    #[test]
    fn schedule_inside_ten_minute_window_blocks_with_reason() {
        let now = Local::now();
        let s = schedule("Morning", "daily", true, at(now, 5));
        let g = evaluate_update_install_guard(false, 0, &[s], now);
        assert!(!g.allowed);
        assert_eq!(g.reason, "schedule");
        assert_eq!(g.minutes_until_run, Some(5));
        assert_eq!(g.detail, "Morning");
    }

    #[test]
    fn schedule_exactly_at_window_boundary_is_blocked() {
        let now = Local::now();
        let s = schedule("Edge", "daily", true, at(now, UPDATE_INSTALL_BLOCK_MINUTES));
        let g = evaluate_update_install_guard(false, 0, &[s], now);
        assert!(!g.allowed);
        assert_eq!(g.reason, "schedule");
        assert_eq!(g.minutes_until_run, Some(10));
    }

    #[test]
    fn schedule_outside_window_allows_install() {
        let now = Local::now();
        let s = schedule("Later", "daily", true, at(now, 11));
        let g = evaluate_update_install_guard(false, 0, &[s], now);
        assert!(g.allowed);
    }

    #[test]
    fn overdue_schedule_blocks() {
        let now = Local::now();
        let s = schedule("Late", "daily", true, at(now, -3));
        let g = evaluate_update_install_guard(false, 0, &[s], now);
        assert!(!g.allowed);
        assert_eq!(g.reason, "schedule");
        assert_eq!(g.minutes_until_run, Some(0));
        assert_eq!(g.detail, "Late");
    }

    #[test]
    fn disabled_schedule_is_ignored() {
        let now = Local::now();
        let s = schedule("Off", "daily", false, at(now, 1));
        let g = evaluate_update_install_guard(false, 0, &[s], now);
        assert!(g.allowed);
    }

    #[test]
    fn multiple_schedules_pick_the_nearest_one() {
        let now = Local::now();
        let a = schedule("Soon", "daily", true, at(now, 4));
        let b = schedule("Sooner", "daily", true, at(now, 2));
        let g = evaluate_update_install_guard(false, 0, &[a, b], now);
        assert!(!g.allowed);
        assert_eq!(g.detail, "Sooner");
        assert_eq!(g.minutes_until_run, Some(2));
    }

    #[test]
    fn enabled_idle_schedule_without_next_run_is_conservatively_blocked() {
        let now = Local::now();
        let s = schedule("When idle", "idle", true, None);
        let g = evaluate_update_install_guard(false, 0, &[s], now);
        assert!(!g.allowed);
        assert_eq!(g.reason, "schedule_idle");
        assert_eq!(g.detail, "When idle");
        assert_eq!(g.minutes_until_run, None);
    }

    #[test]
    fn enabled_periodic_schedule_without_next_run_is_treated_as_due() {
        let now = Local::now();
        let s = schedule("Broken", "interval", true, None);
        let g = evaluate_update_install_guard(false, 0, &[s], now);
        assert!(!g.allowed);
        assert_eq!(g.reason, "schedule");
        assert_eq!(g.minutes_until_run, Some(0));
    }

    #[test]
    fn completed_once_schedule_without_next_run_does_not_block() {
        let now = Local::now();
        let s = schedule("Done", "once", true, None);
        let g = evaluate_update_install_guard(false, 0, &[s], now);
        assert!(g.allowed);
    }

    #[test]
    fn unparsable_next_run_is_treated_conservatively() {
        let now = Local::now();
        let s = schedule("Garbled", "daily", true, Some("not-a-date".into()));
        let g = evaluate_update_install_guard(false, 0, &[s], now);
        assert!(!g.allowed);
        assert_eq!(g.reason, "schedule");
        assert_eq!(g.minutes_until_run, Some(0));
    }
}
