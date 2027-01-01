//! Pure scheduling logic: next-run computation, seasonal prompts and
//! per-schedule prompt selection. No I/O happens here so everything is unit
//! testable.

use chrono::{Datelike, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Weekday};
use rand::seq::SliceRandom;
use rand::Rng;
use wallpaper_core::Schedule;

/// Compute the next execution time of `schedule` after `now`.
///
/// Returns `None` when the schedule has no future occurrence (a one-time
/// schedule in the past, or an invalid configuration).
pub fn next_run(schedule: &Schedule, now: NaiveDateTime) -> Option<NaiveDateTime> {
    let params = &schedule.params;
    match schedule.mode.as_str() {
        "once" => {
            let date = NaiveDate::parse_from_str(&params.date, "%Y-%m-%d").ok()?;
            let time = parse_time(&params.time)?;
            let dt = date.and_time(time);
            if dt > now {
                Some(dt)
            } else {
                None
            }
        }
        "daily" => {
            let time = parse_time(&params.time)?;
            let today = now.date().and_time(time);
            if today > now {
                Some(today)
            } else {
                Some(today + Duration::days(1))
            }
        }
        "weekly" => {
            let time = parse_time(&params.time)?;
            let mut days: Vec<u32> = params.weekdays.clone();
            days.sort_unstable();
            days.dedup();
            if days.is_empty() {
                return None;
            }
            // Search the next 8 days so today is included when still ahead.
            for offset in 0..8i64 {
                let date = now.date() + Duration::days(offset);
                let iso = date.weekday().number_from_monday();
                if days.contains(&iso) {
                    let dt = date.and_time(time);
                    if dt > now {
                        return Some(dt);
                    }
                }
            }
            None
        }
        "interval" => {
            let minutes = params.interval_minutes.max(1) as i64;
            let base = schedule
                .last_run_at
                .as_deref()
                .and_then(parse_rfc3339_naive)
                .filter(|last| *last <= now)
                .unwrap_or(now);
            let next = base + Duration::minutes(minutes);
            Some(if next <= now { now + Duration::seconds(30) } else { next })
        }
        "idle" => {
            // Idle-trigger schedules are always due; the scheduler loop gates
            // them on the live idle/resource conditions and applies a cooldown
            // after each run.
            Some(now)
        }
        "seasonal" => {
            let time = parse_time(&params.time).unwrap_or_else(|| NaiveTime::from_hms_opt(6, 0, 0).unwrap());
            let season = match params.season.as_str() {
                "spring" | "summer" | "autumn" | "winter" => params.season.clone(),
                _ => current_season(now.date()).0.to_string(),
            };
            let start = next_season_start(now.date(), &season);
            Some(start.and_time(time))
        }
        _ => None,
    }
}

/// Refresh `next_run_at` on the schedule (RFC3339, local timezone).
pub fn refresh_next_run(schedule: &mut Schedule, now: NaiveDateTime) {
    schedule.next_run_at = next_run(schedule, now).map(|dt| {
        Local
            .from_local_datetime(&dt)
            .earliest()
            .map(|d| d.to_rfc3339())
            .unwrap_or_else(|| dt.format("%Y-%m-%dT%H:%M:%S").to_string())
    });
}

fn parse_time(s: &str) -> Option<NaiveTime> {
    let mut it = s.split(':');
    let h: u32 = it.next()?.trim().parse().ok()?;
    let m: u32 = it.next()?.trim().parse().ok()?;
    if it.next().is_some() || h > 23 || m > 59 {
        return None;
    }
    NaiveTime::from_hms_opt(h, m, 0)
}

fn parse_rfc3339_naive(s: &str) -> Option<NaiveDateTime> {
    chrono::DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|dt| dt.naive_local())
}

/// Current season for the northern hemisphere plus the year it started in.
pub fn current_season(date: NaiveDate) -> (&'static str, i32) {
    let m = date.month();
    let y = date.year();
    match m {
        3..=5 => ("spring", y),
        6..=8 => ("summer", y),
        9..=11 => ("autumn", y),
        12 => ("winter", y),
        _ => ("winter", y - 1),
    }
}

fn season_start_month(season: &str) -> Option<u32> {
    match season {
        "spring" => Some(3),
        "summer" => Some(6),
        "autumn" => Some(9),
        "winter" => Some(12),
        _ => None,
    }
}

/// First day of the next occurrence of `season` after `today`.
fn next_season_start(today: NaiveDate, season: &str) -> NaiveDate {
    let month = season_start_month(season).unwrap_or(3);
    let mut year = today.year();
    let mut candidate = NaiveDate::from_ymd_opt(year, month, 1).unwrap_or(today);
    if candidate <= today {
        year += 1;
        candidate = NaiveDate::from_ymd_opt(year, month, 1).unwrap_or(candidate);
    }
    candidate
}

/// Seasonal prompt for a season and hemisphere, used when the schedule has no
/// explicit prompt.
pub fn seasonal_prompt(season: &str, hemisphere: &str) -> &'static str {
    let southern = hemisphere.eq_ignore_ascii_case("south");
    match (season, southern) {
        ("spring", false) => "Spring meadow in full bloom, cherry blossoms, soft morning light, ultra detailed landscape photography",
        ("spring", true) => "Autumn park with golden leaves, crisp air, warm afternoon light, ultra detailed landscape photography",
        ("summer", false) => "Sunny summer coastline, turquoise water, dramatic clouds, golden hour, ultra detailed landscape photography",
        ("summer", true) => "Winter forest after snowfall, blue shadows, low sun through the trees, ultra detailed landscape photography",
        ("autumn", false) => "Autumn forest with red and gold leaves, misty morning, a quiet path, ultra detailed landscape photography",
        ("autumn", true) => "Spring garden after rain, fresh green leaves, soft light, ultra detailed landscape photography",
        ("winter", false) => "Snow covered mountain village at dusk, warm window lights, falling snow, ultra detailed landscape photography",
        ("winter", true) => "Hot summer desert dunes at sunset, long shadows, clear sky, ultra detailed landscape photography",
        _ => "Beautiful natural landscape, cinematic lighting, ultra detailed photography",
    }
}

/// Prompt and optional negative prompt resolved for a single schedule run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PromptPick {
    pub prompt: String,
    pub negative_prompt: String,
}

/// Resolve the prompt pair used for a schedule run.
///
/// - A non-empty `params.prompt_list` takes precedence for every timing mode:
///   one entry with a non-empty trimmed prompt is picked uniformly at random
///   and its prompt/negative prompt are returned (both trimmed). Blank entries
///   are ignored defensively; if none are valid the rules below apply.
/// - A seasonal schedule with an empty fixed prompt uses the built-in seasonal
///   prompt for the schedule's season (or the current season) and hemisphere.
/// - Otherwise the schedule's fixed `prompt` is used with an empty negative
///   override (the schedule/global negative prompt is applied by the caller).
pub fn pick_schedule_prompt(
    schedule: &Schedule,
    hemisphere: &str,
    rng: &mut impl Rng,
) -> PromptPick {
    pick_schedule_prompt_with_override(schedule, hemisphere, "auto", rng)
}

/// Like [`pick_schedule_prompt`], but also honours the global season override
/// (`auto` / `spring` / `summer` / `autumn` / `winter`) when a seasonal
/// schedule uses the automatic season. An explicit per-schedule season always
/// wins over the global override.
pub fn pick_schedule_prompt_with_override(
    schedule: &Schedule,
    hemisphere: &str,
    season_override: &str,
    rng: &mut impl Rng,
) -> PromptPick {
    let params = &schedule.params;
    let candidates: Vec<_> = params
        .prompt_list
        .iter()
        .filter(|entry| !entry.prompt.trim().is_empty())
        .collect();
    if let Some(entry) = candidates.choose(rng) {
        return PromptPick {
            prompt: entry.prompt.trim().to_string(),
            negative_prompt: entry.negative_prompt.trim().to_string(),
        };
    }
    if schedule.mode == "seasonal" && schedule.prompt.trim().is_empty() {
        let fixed = |value: &str| match value.trim().to_ascii_lowercase().as_str() {
            "spring" | "summer" | "autumn" | "winter" => {
                Some(value.trim().to_ascii_lowercase())
            }
            _ => None,
        };
        let season = fixed(&params.season)
            .or_else(|| fixed(season_override))
            .unwrap_or_else(|| current_season(Local::now().date_naive()).0.to_string());
        return PromptPick {
            prompt: seasonal_prompt(&season, hemisphere).to_string(),
            negative_prompt: String::new(),
        };
    }
    PromptPick {
        prompt: schedule.prompt.clone(),
        negative_prompt: String::new(),
    }
}

/// Resolve the prompt text used for a schedule run.
pub fn schedule_prompt(schedule: &Schedule, hemisphere: &str, rng: &mut impl Rng) -> String {
    pick_schedule_prompt(schedule, hemisphere, rng).prompt
}

/// Conditions that must be satisfied before a background/scheduled job may be
/// started. All checks are evaluated *before* anything is enqueued or any
/// GPU/RAM budget is consumed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunConditions {
    /// Require the interactive desktop to be idle for `min_idle_secs`.
    pub require_idle: bool,
    pub min_idle_secs: u64,
    /// Require the desktop session to be locked.
    pub require_locked: bool,
    /// Treat a locked desktop as satisfying the idle requirement (used by
    /// idle-trigger schedules so a lock screen counts as PC idle).
    pub locked_counts_as_idle: bool,
    /// Maximum CPU usage percent (0 = no CPU check).
    pub max_cpu_percent: f32,
    /// Maximum GPU usage percent (0 = no GPU check).
    pub max_gpu_percent: f32,
    /// Minimum free physical RAM in MB (0 = no RAM check).
    pub min_free_ram_mb: u64,
}

/// Snapshot of the machine / user state used by [`evaluate_conditions`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConditionInput {
    pub has_user: bool,
    pub scheduler_paused: bool,
    /// True while another job is running or queued.
    pub busy: bool,
    pub locked: bool,
    pub idle_secs: u64,
    pub on_battery: bool,
    pub pause_on_battery: bool,
    pub cpu_percent: f32,
    /// GPU utilization percent; None when the counters are unavailable.
    pub gpu_percent: Option<f32>,
    pub avail_ram_mb: u64,
}

/// Check every pre-run condition. `Ok(())` means the background job may run;
/// `Err(reason)` explains which condition was not met (the schedule is then
/// postponed and retried later instead of being skipped or started blindly).
pub fn evaluate_conditions(req: &RunConditions, input: &ConditionInput) -> Result<(), String> {
    if !input.has_user {
        return Err("no interactive user is signed in".into());
    }
    if input.scheduler_paused {
        return Err("scheduler is paused".into());
    }
    if input.busy {
        return Err("another generation job is running or queued".into());
    }
    if input.on_battery && input.pause_on_battery {
        return Err("running on battery power (schedules paused on battery)".into());
    }
    if req.require_locked && !input.locked {
        return Err("desktop is not locked".into());
    }
    let locked_is_idle = req.locked_counts_as_idle && input.locked;
    if req.require_idle && !locked_is_idle && input.idle_secs < req.min_idle_secs {
        return Err(format!(
            "desktop idle {}s, requires at least {}s",
            input.idle_secs, req.min_idle_secs
        ));
    }
    if req.max_cpu_percent > 0.0 && input.cpu_percent > req.max_cpu_percent {
        return Err(format!(
            "CPU load {:.1}% is above the {:.1}% limit",
            input.cpu_percent, req.max_cpu_percent
        ));
    }
    if req.min_free_ram_mb > 0 && input.avail_ram_mb < req.min_free_ram_mb {
        return Err(format!(
            "free RAM {} MB is below the required {} MB",
            input.avail_ram_mb, req.min_free_ram_mb
        ));
    }
    // 0 and negative limits disable the GPU check. NaN and +infinity are not
    // "off": they keep the check enabled and fail closed as unavailable below.
    let gpu_check_enabled = !(req.max_gpu_percent <= 0.0);
    if gpu_check_enabled {
        if !req.max_gpu_percent.is_finite() {
            return Err("GPU load is unavailable".to_string());
        }
        let limit = req.max_gpu_percent.clamp(0.0, 100.0);
        match input.gpu_percent {
            Some(g) if g.is_finite() => {
                let gpu = g.clamp(0.0, 100.0);
                if gpu > limit + 0.001 {
                    return Err(format!(
                        "GPU load {:.0}% is above the limit of {:.0}%",
                        gpu, limit
                    ));
                }
            }
            _ => return Err("GPU load is unavailable".to_string()),
        }
    }
    Ok(())
}

/// Weekday helper for the GUI (1 = Monday).
pub fn weekday_number(w: Weekday) -> u32 {
    w.number_from_monday()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn dt(y: i32, m: u32, d: u32, h: u32, mi: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(y, m, d)
            .unwrap()
            .and_hms_opt(h, mi, 0)
            .unwrap()
    }

    fn schedule(mode: &str) -> Schedule {
        use wallpaper_core::ScheduleParams;
        Schedule {
            id: "s1".into(),
            name: "test".into(),
            mode: mode.into(),
            enabled: true,
            prompt: "p".into(),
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

    #[test]
    fn daily_before_and_after_time() {
        let s = schedule("daily");
        assert_eq!(next_run(&s, dt(2026, 3, 10, 8, 0)), Some(dt(2026, 3, 10, 9, 30)));
        assert_eq!(next_run(&s, dt(2026, 3, 10, 10, 0)), Some(dt(2026, 3, 11, 9, 30)));
    }

    #[test]
    fn weekly_picks_selected_day() {
        let mut s = schedule("weekly");
        // 2026-03-10 is a Tuesday. Weekday 5 = Friday.
        s.params.weekdays = vec![5];
        assert_eq!(next_run(&s, dt(2026, 3, 10, 8, 0)), Some(dt(2026, 3, 13, 9, 30)));
    }

    #[test]
    fn once_in_the_past_has_no_next_run() {
        let mut s = schedule("once");
        s.params.date = "2020-01-01".into();
        assert_eq!(next_run(&s, dt(2026, 3, 10, 8, 0)), None);
    }

    #[test]
    fn interval_uses_last_run() {
        let mut s = schedule("interval");
        s.params.interval_minutes = 30;
        s.last_run_at = Some(
            Local
                .with_ymd_and_hms(2026, 3, 10, 8, 0, 0)
                .unwrap()
                .to_rfc3339(),
        );
        assert_eq!(next_run(&s, dt(2026, 3, 10, 8, 10)), Some(dt(2026, 3, 10, 8, 30)));
    }

    #[test]
    fn idle_mode_is_always_due() {
        let s = schedule("idle");
        let now = dt(2026, 3, 10, 8, 0);
        assert_eq!(next_run(&s, now), Some(now));
    }

    #[test]
    fn interval_in_the_past_returns_soon() {
        let mut s = schedule("interval");
        s.params.interval_minutes = 30;
        s.last_run_at = Some(
            Local
                .with_ymd_and_hms(2026, 3, 10, 5, 0, 0)
                .unwrap()
                .to_rfc3339(),
        );
        let now = dt(2026, 3, 10, 8, 0);
        let next = next_run(&s, now).unwrap();
        assert!(next > now && next <= now + Duration::minutes(1));
    }

    #[test]
    fn seasonal_next_start_is_in_the_future() {
        let mut s = schedule("seasonal");
        s.params.season = "summer".into();
        let next = next_run(&s, dt(2026, 3, 10, 8, 0)).unwrap();
        assert_eq!(next.date(), NaiveDate::from_ymd_opt(2026, 6, 1).unwrap());
    }

    #[test]
    fn season_detection_wraps_year() {
        assert_eq!(current_season(NaiveDate::from_ymd_opt(2026, 1, 15).unwrap()), ("winter", 2025));
        assert_eq!(current_season(NaiveDate::from_ymd_opt(2026, 7, 1).unwrap()), ("summer", 2026));
    }

    #[test]
    fn fixed_prompt_is_used_for_daily_and_interval_modes_without_a_list() {
        use wallpaper_core::SchedulePrompt;
        let mut rng = rand::thread_rng();
        let daily = schedule("daily");
        let pick = pick_schedule_prompt(&daily, "north", &mut rng);
        assert_eq!(pick.prompt, "p");
        assert_eq!(pick.negative_prompt, "");
        assert_eq!(schedule_prompt(&daily, "north", &mut rng), "p");

        let mut interval = schedule("interval");
        interval.params.interval_minutes = 60;
        // Legacy fields are never consulted even if someone constructs them.
        interval.params.custom_prompt = Some("legacy custom".into());
        interval.params.categories = vec!["Space".into(), "custom:legacy".into()];
        interval.params.prompt_list = vec![SchedulePrompt { prompt: "  ".into(), negative_prompt: "x".into() }];
        let pick = pick_schedule_prompt(&interval, "north", &mut rng);
        assert_eq!(pick.prompt, "p");
        assert_eq!(pick.negative_prompt, "");
    }

    #[test]
    fn single_entry_prompt_list_returns_entry_prompt_and_negative() {
        use wallpaper_core::SchedulePrompt;
        let mut s = schedule("daily");
        s.params.prompt_list = vec![SchedulePrompt {
            prompt: "  misty valley  ".into(),
            negative_prompt: "  blurry  ".into(),
        }];
        let mut rng = rand::thread_rng();
        let pick = pick_schedule_prompt(&s, "north", &mut rng);
        assert_eq!(pick.prompt, "misty valley");
        assert_eq!(pick.negative_prompt, "blurry");
        assert_eq!(schedule_prompt(&s, "north", &mut rng), "misty valley");
    }

    #[test]
    fn multi_entry_prompt_list_picks_entries_with_their_negative_prompt() {
        use wallpaper_core::SchedulePrompt;
        let mut s = schedule("interval");
        s.params.interval_minutes = 30;
        s.params.prompt_list = vec![
            SchedulePrompt { prompt: "first".into(), negative_prompt: "neg one".into() },
            SchedulePrompt { prompt: "   ".into(), negative_prompt: "ignored".into() },
            SchedulePrompt { prompt: "second".into(), negative_prompt: String::new() },
        ];
        let mut rng = rand::thread_rng();
        let mut seen_first = false;
        let mut seen_second = false;
        for _ in 0..200 {
            let pick = pick_schedule_prompt(&s, "north", &mut rng);
            match pick.prompt.as_str() {
                "first" => {
                    assert_eq!(pick.negative_prompt, "neg one");
                    seen_first = true;
                }
                "second" => {
                    assert_eq!(pick.negative_prompt, "");
                    seen_second = true;
                }
                other => panic!("unexpected prompt picked: {other}"),
            }
        }
        assert!(seen_first && seen_second, "both valid entries should be reachable");
    }

    #[test]
    fn seasonal_prompt_falls_back_only_with_empty_fixed_prompt() {
        use wallpaper_core::SchedulePrompt;
        let mut rng = rand::thread_rng();
        let mut s = schedule("seasonal");
        s.prompt.clear();
        s.params.season = "winter".into();
        let pick = pick_schedule_prompt(&s, "north", &mut rng);
        assert_eq!(pick.prompt, seasonal_prompt("winter", "north"));
        assert_eq!(pick.negative_prompt, "");
        assert_ne!(
            schedule_prompt(&s, "north", &mut rng),
            schedule_prompt(&s, "south", &mut rng)
        );

        // A prompt list still wins over the seasonal fallback.
        s.params.prompt_list = vec![SchedulePrompt {
            prompt: "list entry".into(),
            negative_prompt: "list negative".into(),
        }];
        let pick = pick_schedule_prompt(&s, "north", &mut rng);
        assert_eq!(pick.prompt, "list entry");
        assert_eq!(pick.negative_prompt, "list negative");
    }

    #[test]
    fn seasonal_prompt_differs_by_hemisphere() {
        assert_ne!(
            seasonal_prompt("winter", "north"),
            seasonal_prompt("winter", "south")
        );
    }

    #[test]
    fn seasonal_auto_uses_global_override_but_explicit_schedule_season_wins() {
        let mut rng = rand::thread_rng();
        let mut s = schedule("seasonal");
        s.prompt.clear();
        s.params.season = "auto".into();
        let pick = pick_schedule_prompt_with_override(&s, "north", "winter", &mut rng);
        assert_eq!(pick.prompt, seasonal_prompt("winter", "north"));
        let pick_south = pick_schedule_prompt_with_override(&s, "south", "autumn", &mut rng);
        assert_eq!(pick_south.prompt, seasonal_prompt("autumn", "south"));

        // Explicit schedule season beats the global override.
        s.params.season = "summer".into();
        let pick = pick_schedule_prompt_with_override(&s, "north", "winter", &mut rng);
        assert_eq!(pick.prompt, seasonal_prompt("summer", "north"));
    }

    fn ok_input() -> ConditionInput {
        ConditionInput {
            has_user: true,
            scheduler_paused: false,
            busy: false,
            locked: false,
            idle_secs: 0,
            on_battery: false,
            pause_on_battery: true,
            cpu_percent: 5.0,
            gpu_percent: Some(5.0),
            avail_ram_mb: 4096,
        }
    }

    #[test]
    fn conditions_allow_when_everything_is_clear() {
        assert!(evaluate_conditions(&RunConditions::default(), &ok_input()).is_ok());
    }

    #[test]
    fn conditions_reject_no_user_paused_busy_battery() {
        let req = RunConditions::default();
        let mut i = ok_input();
        i.has_user = false;
        assert!(evaluate_conditions(&req, &i).unwrap_err().contains("user"));
        i = ok_input();
        i.scheduler_paused = true;
        assert!(evaluate_conditions(&req, &i).unwrap_err().contains("paused"));
        i = ok_input();
        i.busy = true;
        assert!(evaluate_conditions(&req, &i).unwrap_err().contains("running or queued"));
        i = ok_input();
        i.on_battery = true;
        assert!(evaluate_conditions(&req, &i).unwrap_err().contains("battery"));
        i.pause_on_battery = false;
        assert!(evaluate_conditions(&req, &i).is_ok());
    }

    #[test]
    fn conditions_enforce_idle_and_locked() {
        let req = RunConditions {
            require_idle: true,
            min_idle_secs: 600,
            require_locked: true,
            ..Default::default()
        };
        let mut i = ok_input();
        assert!(evaluate_conditions(&req, &i).unwrap_err().contains("not locked"));
        i.locked = true;
        i.idle_secs = 599;
        assert!(evaluate_conditions(&req, &i).unwrap_err().contains("idle 599s"));
        i.idle_secs = 600;
        assert!(evaluate_conditions(&req, &i).is_ok());
    }

    #[test]
    fn locked_desktop_can_satisfy_idle_for_idle_trigger() {
        let req = RunConditions {
            require_idle: true,
            min_idle_secs: 600,
            locked_counts_as_idle: true,
            ..Default::default()
        };
        let mut i = ok_input();
        i.locked = true;
        i.idle_secs = 0;
        assert!(evaluate_conditions(&req, &i).is_ok());
        i.locked = false;
        assert!(evaluate_conditions(&req, &i).is_err());
        i.idle_secs = 600;
        assert!(evaluate_conditions(&req, &i).is_ok());
        // The default keeps strict idle semantics (lock alone is not idle).
        let strict = RunConditions {
            require_idle: true,
            min_idle_secs: 600,
            ..Default::default()
        };
        i.locked = true;
        i.idle_secs = 0;
        assert!(evaluate_conditions(&strict, &i).is_err());
    }

    #[test]
    fn conditions_enforce_cpu_and_ram_limits() {
        let req = RunConditions {
            max_cpu_percent: 20.0,
            min_free_ram_mb: 1024,
            ..Default::default()
        };
        let mut i = ok_input();
        i.cpu_percent = 55.0;
        assert!(evaluate_conditions(&req, &i).unwrap_err().contains("CPU load 55.0%"));
        i.cpu_percent = 20.0;
        assert!(evaluate_conditions(&req, &i).is_ok());
        i.avail_ram_mb = 512;
        assert!(evaluate_conditions(&req, &i).unwrap_err().contains("free RAM 512 MB"));
        // Limits of 0 disable the respective check.
        i.cpu_percent = 99.0;
        i.avail_ram_mb = 1;
        assert!(evaluate_conditions(&RunConditions::default(), &i).is_ok());
    }

    #[test]
    fn conditions_gpu_passes_within_limit() {
        let req = RunConditions { max_gpu_percent: 35.0, ..Default::default() };
        let mut i = ok_input();
        i.gpu_percent = Some(35.0);
        assert!(evaluate_conditions(&req, &i).is_ok());
        i.gpu_percent = Some(10.0);
        assert!(evaluate_conditions(&req, &i).is_ok());
        // Small floating point tolerance above the limit passes.
        i.gpu_percent = Some(35.0005);
        assert!(evaluate_conditions(&req, &i).is_ok());
        // Values outside 0..100 are clamped before comparison.
        i.gpu_percent = Some(-5.0);
        assert!(evaluate_conditions(&req, &i).is_ok());
    }

    #[test]
    fn conditions_gpu_fails_above_limit() {
        let req = RunConditions { max_gpu_percent: 35.0, ..Default::default() };
        let mut i = ok_input();
        i.gpu_percent = Some(55.0);
        let err = evaluate_conditions(&req, &i).unwrap_err();
        assert_eq!(err, "GPU load 55% is above the limit of 35%");
        i.gpu_percent = Some(150.0);
        let err = evaluate_conditions(&req, &i).unwrap_err();
        assert_eq!(err, "GPU load 100% is above the limit of 35%");
    }

    #[test]
    fn conditions_gpu_unavailable_fails_when_check_enabled() {
        let req = RunConditions { max_gpu_percent: 35.0, ..Default::default() };
        let mut i = ok_input();
        i.gpu_percent = None;
        assert_eq!(
            evaluate_conditions(&req, &i).unwrap_err(),
            "GPU load is unavailable"
        );
        // Unavailable GPU is fine when the check is disabled.
        assert!(evaluate_conditions(&RunConditions::default(), &i).is_ok());
    }

    #[test]
    fn conditions_gpu_non_finite_reading_is_unavailable() {
        let req = RunConditions { max_gpu_percent: 35.0, ..Default::default() };
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut i = ok_input();
            i.gpu_percent = Some(bad);
            assert_eq!(
                evaluate_conditions(&req, &i).unwrap_err(),
                "GPU load is unavailable",
                "reading {bad} must fail closed"
            );
        }
        // Non-finite readings still pass when the check is disabled.
        let mut i = ok_input();
        i.gpu_percent = Some(f32::NAN);
        assert!(evaluate_conditions(&RunConditions::default(), &i).is_ok());
    }

    #[test]
    fn conditions_gpu_nan_or_infinite_threshold_fails_closed() {
        let mut i = ok_input();
        i.gpu_percent = Some(5.0);
        for bad in [f32::NAN, f32::INFINITY] {
            let req = RunConditions { max_gpu_percent: bad, ..Default::default() };
            assert_eq!(
                evaluate_conditions(&req, &i).unwrap_err(),
                "GPU load is unavailable",
                "threshold {bad} must fail closed"
            );
            i.gpu_percent = None;
            assert_eq!(
                evaluate_conditions(&req, &i).unwrap_err(),
                "GPU load is unavailable"
            );
            i.gpu_percent = Some(5.0);
        }
        // Negative infinity counts as a negative (off) threshold.
        let neg_inf = RunConditions { max_gpu_percent: f32::NEG_INFINITY, ..Default::default() };
        let mut i = ok_input();
        i.gpu_percent = Some(99.0);
        assert!(evaluate_conditions(&neg_inf, &i).is_ok());
        i.gpu_percent = None;
        assert!(evaluate_conditions(&neg_inf, &i).is_ok());
    }

    #[test]
    fn conditions_gpu_zero_or_negative_disables_check() {
        let mut i = ok_input();
        i.gpu_percent = Some(99.0);
        let zero = RunConditions { max_gpu_percent: 0.0, ..Default::default() };
        assert!(evaluate_conditions(&zero, &i).is_ok());
        let negative = RunConditions { max_gpu_percent: -10.0, ..Default::default() };
        assert!(evaluate_conditions(&negative, &i).is_ok());
        i.gpu_percent = None;
        assert!(evaluate_conditions(&zero, &i).is_ok());
        assert!(evaluate_conditions(&negative, &i).is_ok());
    }

    #[test]
    fn conditions_cpu_and_gpu_checks_are_independent() {
        // GPU passing does not bypass the CPU check.
        let req = RunConditions {
            max_cpu_percent: 20.0,
            max_gpu_percent: 35.0,
            ..Default::default()
        };
        let mut i = ok_input();
        i.cpu_percent = 55.0;
        i.gpu_percent = Some(5.0);
        assert!(evaluate_conditions(&req, &i).unwrap_err().contains("CPU load 55.0%"));
        // CPU passing does not bypass the GPU check.
        i.cpu_percent = 5.0;
        i.gpu_percent = Some(80.0);
        assert!(evaluate_conditions(&req, &i).unwrap_err().contains("GPU load 80%"));
        // Both passing.
        i.gpu_percent = Some(5.0);
        assert!(evaluate_conditions(&req, &i).is_ok());
        // CPU limit of 0 leaves GPU check active.
        let gpu_only = RunConditions { max_gpu_percent: 35.0, ..Default::default() };
        i.cpu_percent = 99.0;
        i.gpu_percent = Some(50.0);
        assert!(evaluate_conditions(&gpu_only, &i).unwrap_err().contains("GPU load 50%"));
        i.gpu_percent = Some(5.0);
        assert!(evaluate_conditions(&gpu_only, &i).is_ok());
        // GPU limit of 0 leaves CPU check active.
        let cpu_only = RunConditions { max_cpu_percent: 20.0, ..Default::default() };
        i.cpu_percent = 99.0;
        i.gpu_percent = Some(99.0);
        assert!(evaluate_conditions(&cpu_only, &i).unwrap_err().contains("CPU load 99.0%"));
    }
}
