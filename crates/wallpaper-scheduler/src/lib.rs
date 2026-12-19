//! Pure scheduling logic: next-run computation, seasonal prompts and random
//! prompt selection. No I/O happens here so everything is unit testable.

use chrono::{Datelike, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Weekday};
use rand::seq::SliceRandom;
use rand::Rng;
use wallpaper_core::{RandomPrompt, Schedule};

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
        "interval" | "random" => {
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

/// Resolve the prompt used for a schedule run.
pub fn schedule_prompt(schedule: &Schedule, hemisphere: &str, rng: &mut impl Rng) -> String {
    let params = &schedule.params;
    if schedule.mode == "random" {
        if let Some(custom) = params.custom_prompt.as_ref().filter(|p| !p.trim().is_empty()) {
            return custom.clone();
        }
        let custom: Vec<RandomPrompt> = params
            .categories
            .iter()
            .filter(|c| c.starts_with("custom:"))
            .map(|c| RandomPrompt {
                category: c.clone(),
                prompt: c.trim_start_matches("custom:").to_string(),
            })
            .collect();
        return random_prompt(&params.categories, &custom, rng);
    }
    if schedule.mode == "seasonal" && schedule.prompt.trim().is_empty() {
        let season = match params.season.as_str() {
            "spring" | "summer" | "autumn" | "winter" => params.season.clone(),
            _ => current_season(Local::now().date_naive()).0.to_string(),
        };
        return seasonal_prompt(&season, hemisphere).to_string();
    }
    schedule.prompt.clone()
}

/// Pick a random prompt from the built-in category prompts.
pub fn random_prompt(
    categories: &[String],
    custom: &[RandomPrompt],
    rng: &mut impl Rng,
) -> String {
    let mut pool: Vec<String> = Vec::new();
    for c in categories {
        if c.starts_with("custom:") {
            pool.push(c.trim_start_matches("custom:").to_string());
            continue;
        }
        if let Some(list) = category_prompts(c) {
            pool.extend(list.iter().map(|s| s.to_string()));
        }
    }
    pool.extend(custom.iter().map(|c| c.prompt.clone()));
    if pool.is_empty() {
        pool.extend(
            category_prompts("Nature")
                .unwrap_or(&[])
                .iter()
                .map(|s| s.to_string()),
        );
    }
    pool.choose(rng).cloned().unwrap_or_else(|| {
        "Beautiful natural landscape, cinematic lighting, ultra detailed photography".to_string()
    })
}

/// Built-in prompt collection per category.
pub fn category_prompts(category: &str) -> Option<&'static [&'static str]> {
    let list: &'static [&'static str] = match category {
        "Nature" => &[
            "Misty pine forest at dawn, sunbeams through the trees, ultra detailed photography",
            "Wild river valley with green hills, dramatic clouds, golden hour, ultra detailed",
            "Lavender field at sunset, warm light, distant mountains, ultra detailed photography",
            "Tropical waterfall in a jungle, turquoise pool, lush foliage, ultra detailed",
        ],
        "Mountains" => &[
            "Snowy mountain peak above a sea of clouds at sunrise, ultra detailed landscape",
            "Alpine lake reflecting jagged peaks, clear water, morning light, ultra detailed",
            "Rocky mountain ridge in autumn, low clouds, dramatic light, ultra detailed",
            "Mountain road winding through a valley, morning fog, cinematic, ultra detailed",
        ],
        "Cities" => &[
            "Night city skyline with lights reflecting in the river, long exposure, ultra detailed",
            "Rainy street in an old European city, warm shop windows, reflections, ultra detailed",
            "Tokyo crossing at night, neon signs, motion blur, cinematic photography",
            "Quiet canal houses at blue hour, calm water, warm windows, ultra detailed",
        ],
        "Cars" => &[
            "Black sports car on a mountain road at sunset, low angle, cinematic lighting",
            "Classic muscle car in a neon lit garage, wet concrete, reflections, ultra detailed",
            "Off road SUV on a desert trail, dust in the air, golden hour, ultra detailed",
            "Electric concept car in a minimalist studio, soft reflections, ultra detailed",
        ],
        "Cyberpunk" => &[
            "Cyberpunk alley in the rain, neon signs, holographic ads, cinematic, ultra detailed",
            "Futuristic city above the clouds, flying vehicles, purple sky, ultra detailed",
            "Cyberpunk street market at night, glowing stalls, dense atmosphere, ultra detailed",
            "Neon lit rooftop overlooking a megacity, fog, cinematic lighting, ultra detailed",
        ],
        "Space" => &[
            "Nebula with vivid colors and dense star fields, deep space, ultra detailed",
            "Ringed planet seen from a moon, ice geysers, dramatic light, ultra detailed",
            "Astronaut floating above Earth at night, city lights below, ultra detailed",
            "Spiral galaxy seen through a telescope, dust lanes, deep space, ultra detailed",
        ],
        "Minimalism" => &[
            "Minimalist beige wall with a single plant shadow, soft light, ultra clean composition",
            "Single white staircase on a concrete wall, geometric shadows, minimalist photography",
            "Calm sea horizon in pastel colors, minimal composition, soft gradient",
            "One chair in an empty bright room, long shadow, minimalist photography",
        ],
        "Anime" => &[
            "Anime style girl on a rooftop at sunset, city below, warm colors, detailed background",
            "Anime landscape with a train crossing a green valley, clouds, detailed background",
            "Anime style night street with lanterns, rain, reflections, detailed background",
            "Anime style sky with huge clouds above a small town, summer, detailed background",
        ],
        "Abstract" => &[
            "Abstract flowing shapes in deep purple and gold, smooth gradients, ultra detailed render",
            "Liquid metal waves, iridescent reflections, dark background, 3d render",
            "Geometric paper layers with soft shadows, pastel palette, minimalist render",
            "Glowing particles forming a wave, dark background, cinematic, 3d render",
        ],
        _ => return None,
    };
    Some(list)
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
    /// Maximum CPU usage percent (0 = no CPU check).
    pub max_cpu_percent: f32,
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
    if req.require_idle && input.idle_secs < req.min_idle_secs {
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
    fn random_prompt_is_from_selected_category() {
        let mut rng = rand::thread_rng();
        let cats = vec!["Space".to_string()];
        for _ in 0..20 {
            let p = random_prompt(&cats, &[], &mut rng);
            assert!(category_prompts("Space").unwrap().contains(&p.as_str()));
        }
    }

    #[test]
    fn custom_prompt_wins_for_random_mode() {
        let mut s = schedule("random");
        s.params.interval_minutes = 60;
        s.params.custom_prompt = Some("my custom prompt".into());
        let mut rng = rand::thread_rng();
        assert_eq!(schedule_prompt(&s, "north", &mut rng), "my custom prompt");
    }

    #[test]
    fn seasonal_prompt_differs_by_hemisphere() {
        assert_ne!(
            seasonal_prompt("winter", "north"),
            seasonal_prompt("winter", "south")
        );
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
}
