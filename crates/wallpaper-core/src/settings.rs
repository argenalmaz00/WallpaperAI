use crate::paths;
use crate::types::{LoraRef, PromptPreset, WallpaperTarget};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Persistent configuration. Stored in `%ProgramData%\WallpaperAI\settings.json`
/// and owned by the backend service.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub schema_version: u32,

    // ---- Model & backend ----
    pub default_model_id: String,
    /// `auto`, `cpu`, `cuda`, `vulkan`
    pub backend: String,
    /// Device id from engine enumeration; empty = automatic selection inside backend.
    pub device: String,
    /// CPU threads for manual / foreground generation (0 = automatic, all logical CPUs).
    pub cpu_threads: u32,
    /// CPU cores allowed for inference: empty = all logical CPUs, or a list/range
    /// such as `0,2-5`. Quiet jobs further restrict this to `quiet_threads` cores.
    pub cpu_cores: String,
    pub low_priority: bool,
    /// Optional VAE override file for models that need a separate VAE.
    pub vae_path: String,
    /// Copy imported models and LoRA adapters into the app library folder.
    /// When false, imports register the original file path and are used in
    /// place without copying anything to the library drive.
    pub copy_imports_to_library: bool,
    /// Optional absolute folder for models; empty = default
    /// `<user_data>\models`.
    #[serde(default)]
    pub models_dir: String,
    /// Optional absolute folder for LoRA adapters; empty = default
    /// `<user_data>\loras`.
    #[serde(default)]
    pub loras_dir: String,
    /// Optional absolute folder for generated images; empty = default
    /// Pictures\Wallpaper AI folder.
    #[serde(default)]
    pub images_dir: String,

    // ---- Generation defaults ----
    pub width: u32,
    pub height: u32,
    pub steps: u32,
    pub cfg_scale: f32,
    pub seed: i64,
    pub sampler: String,
    pub scheduler: String,
    pub prompt: String,
    pub negative_prompt: String,
    pub apply_after_manual: bool,
    pub apply_after_scheduled: bool,
    /// Fit generated images exactly to the desktop resolution (centre
    /// cover-crop + resize, no stretching).
    pub auto_fit_desktop: bool,
    /// Allow Lanczos3 upscaling to the desktop target when the generated
    /// image is smaller.
    pub upscale_to_desktop: bool,
    /// LoRA adapters attached by default to generation and schedules.
    pub default_loras: Vec<LoraRef>,

    // ---- Quiet generation ----
    pub quiet_mode: bool,
    pub quiet_threads: u32,
    pub quiet_low_priority: bool,
    /// Advisory memory budget in MB for quiet/scheduled generation.
    pub quiet_memory_limit_mb: u32,
    /// GPU memory cap in MB for quiet generation (0 = engine auto-fit only).
    /// Passed to the engine as `max_vram`; weights beyond the cap are offloaded to RAM.
    pub quiet_gpu_limit_mb: u32,
    /// Minutes without user input after which the user counts as away and
    /// background jobs temporarily run at full power (all checks still apply).
    pub away_minutes: u32,

    // ---- Scheduler / smart resources ----
    pub pause_on_battery: bool,
    pub idle_generation_enabled: bool,
    pub idle_cpu_below: f32,
    /// GPU usage must be below this percentage for idle generation (0 = no GPU check).
    #[serde(default = "default_idle_gpu_below")]
    pub idle_gpu_below: f32,
    pub idle_minutes: u32,
    pub idle_min_free_ram_mb: u64,
    /// Generate a wallpaper when the desktop gets locked (pre-checks: user
    /// present, scheduler active, system load/RAM/battery conditions).
    pub lock_generation_enabled: bool,
    /// Pause/preempt background (quiet/scheduled) jobs when the user becomes
    /// active or resource usage exceeds the thresholds below.
    #[serde(default = "default_preempt_enabled")]
    pub preempt_enabled: bool,
    #[serde(default = "default_preempt_on_user_activity")]
    pub preempt_on_user_activity: bool,
    #[serde(default = "default_preempt_max_cpu_percent")]
    pub preempt_max_cpu_percent: f32,
    #[serde(default = "default_preempt_max_gpu_percent")]
    pub preempt_max_gpu_percent: f32,
    #[serde(default = "default_preempt_min_free_ram_mb")]
    pub preempt_min_free_ram_mb: u64,
    #[serde(default = "default_preempt_critical_free_ram_mb")]
    pub preempt_critical_free_ram_mb: u64,

    // ---- Wallpaper ----
    /// `fill`, `fit`, `stretch`, `center`, `tile`, `span`
    pub wallpaper_fit: String,
    /// Default apply destination: `desktop`, `lock` or `both`.
    #[serde(default)]
    pub wallpaper_target: String,
    /// Empty = all monitors, otherwise monitor device id.
    pub wallpaper_monitor: String,
    pub rotation_enabled: bool,
    pub rotation_interval_minutes: u32,

    // ---- Seasons ----
    pub hemisphere: String,
    pub season_override: String,

    // ---- UI / notifications ----
    /// UI theme: `system` (follow Windows light/dark mode), `light`, `dark`,
    /// or one of the optional palettes (`sepia`, `rose`, `slate`, `forest`,
    /// `ocean`, `aurora`).
    pub theme: String,
    /// UI language: `auto` (follow system), `en`, `ru`.
    pub language: String,
    /// Maximum number of history entries/images retained; `0` = unlimited.
    pub history_limit: u32,
    pub close_to_tray: bool,
    pub notifications_enabled: bool,
    pub first_run_done: bool,
    /// Optional local HTTP API. Disabled by default and not implemented in 1.0.
    pub http_api_enabled: bool,

    pub presets: Vec<PromptPreset>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema_version: 1,
            default_model_id: String::new(),
            backend: "auto".into(),
            device: String::new(),
            cpu_threads: 0,
            cpu_cores: String::new(),
            low_priority: false,
            vae_path: String::new(),
            copy_imports_to_library: true,
            models_dir: String::new(),
            loras_dir: String::new(),
            images_dir: String::new(),
            width: 512,
            height: 512,
            steps: 20,
            cfg_scale: 7.0,
            seed: -1,
            sampler: "auto".into(),
            scheduler: "auto".into(),
            prompt: "A cozy cabin by a mountain lake at sunrise, cinematic lighting, ultra detailed, realistic photography".into(),
            negative_prompt: "blurry, distorted, low quality, watermark, text".into(),
            apply_after_manual: false,
            apply_after_scheduled: true,
            auto_fit_desktop: true,
            upscale_to_desktop: false,
            default_loras: Vec::new(),
            quiet_mode: false,
            quiet_threads: 1,
            quiet_low_priority: true,
            quiet_memory_limit_mb: 2048,
            quiet_gpu_limit_mb: 3072,
            away_minutes: 5,
            pause_on_battery: true,
            idle_generation_enabled: false,
            idle_cpu_below: 20.0,
            idle_gpu_below: default_idle_gpu_below(),
            idle_minutes: 10,
            idle_min_free_ram_mb: 1024,
            lock_generation_enabled: false,
            preempt_enabled: default_preempt_enabled(),
            preempt_on_user_activity: default_preempt_on_user_activity(),
            preempt_max_cpu_percent: default_preempt_max_cpu_percent(),
            preempt_max_gpu_percent: default_preempt_max_gpu_percent(),
            preempt_min_free_ram_mb: default_preempt_min_free_ram_mb(),
            preempt_critical_free_ram_mb: default_preempt_critical_free_ram_mb(),
            wallpaper_fit: "fill".into(),
            wallpaper_target: "desktop".into(),
            wallpaper_monitor: String::new(),
            rotation_enabled: false,
            rotation_interval_minutes: 30,
            hemisphere: "north".into(),
            season_override: "auto".into(),
            theme: "system".into(),
            language: "auto".into(),
            history_limit: 100,
            close_to_tray: true,
            notifications_enabled: true,
            first_run_done: false,
            http_api_enabled: false,
            presets: Vec::new(),
        }
    }
}

fn default_idle_gpu_below() -> f32 {
    20.0
}

fn default_preempt_enabled() -> bool {
    true
}

fn default_preempt_on_user_activity() -> bool {
    true
}

fn default_preempt_max_cpu_percent() -> f32 {
    35.0
}

fn default_preempt_max_gpu_percent() -> f32 {
    35.0
}

fn default_preempt_min_free_ram_mb() -> u64 {
    1024
}

fn default_preempt_critical_free_ram_mb() -> u64 {
    512
}

/// Sanitize a percentage threshold into the finite range 0..=100 (NaN -> 0).
fn sanitize_percent(value: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, 100.0)
    }
}

impl Settings {
    pub fn sanitize(&mut self) {
        if !matches!(self.backend.as_str(), "auto" | "cpu" | "cuda" | "vulkan") {
            self.backend = "auto".into();
        }
        self.width = self.width.clamp(64, 4096);
        self.height = self.height.clamp(64, 4096);
        if self.width % 8 != 0 {
            self.width = (self.width / 8).max(1) * 8;
        }
        if self.height % 8 != 0 {
            self.height = (self.height / 8).max(1) * 8;
        }
        self.steps = self.steps.clamp(1, 150);
        if !self.cfg_scale.is_finite() {
            self.cfg_scale = 7.0;
        }
        self.cfg_scale = self.cfg_scale.clamp(0.0, 30.0);
        if self.seed < -1 {
            self.seed = -1;
        }
        self.quiet_threads = self.quiet_threads.clamp(1, 64);
        self.quiet_memory_limit_mb = self.quiet_memory_limit_mb.clamp(512, 65536);
        self.quiet_gpu_limit_mb = self.quiet_gpu_limit_mb.min(65536);
        self.away_minutes = self.away_minutes.clamp(1, 240);
        self.cpu_threads = self.cpu_threads.min(256);
        self.cpu_cores = match parse_core_mask(&self.cpu_cores) {
            Ok(mask) => core_mask_to_string(mask),
            Err(_) => String::new(),
        };
        self.idle_cpu_below = self.idle_cpu_below.clamp(0.0, 100.0);
        self.idle_gpu_below = sanitize_percent(self.idle_gpu_below);
        self.idle_minutes = self.idle_minutes.clamp(1, 240);
        self.idle_min_free_ram_mb = self.idle_min_free_ram_mb.clamp(0, 1_000_000);
        self.preempt_max_cpu_percent = sanitize_percent(self.preempt_max_cpu_percent);
        self.preempt_max_gpu_percent = sanitize_percent(self.preempt_max_gpu_percent);
        self.preempt_min_free_ram_mb = self.preempt_min_free_ram_mb.clamp(0, 1_000_000);
        self.preempt_critical_free_ram_mb = self.preempt_critical_free_ram_mb.clamp(0, 1_000_000);
        self.default_loras.truncate(16);
        self.default_loras.retain(|l| !l.lora_id.trim().is_empty() || !l.path.trim().is_empty());
        for l in &mut self.default_loras {
            if !l.weight.is_finite() {
                l.weight = 1.0;
            }
            l.weight = l.weight.clamp(-4.0, 4.0);
        }
        if !matches!(self.hemisphere.as_str(), "north" | "south") {
            self.hemisphere = "north".into();
        }
        if !matches!(
            self.season_override.as_str(),
            "auto" | "spring" | "summer" | "autumn" | "winter"
        ) {
            self.season_override = "auto".into();
        }
        if !matches!(
            self.wallpaper_fit.as_str(),
            "fill" | "fit" | "stretch" | "center" | "tile" | "span"
        ) {
            self.wallpaper_fit = "fill".into();
        }
        // Custom library folders: empty = default location under user_data;
        // non-empty must be an absolute path of reasonable length.
        self.models_dir = sanitize_folder_setting(&self.models_dir);
        self.loras_dir = sanitize_folder_setting(&self.loras_dir);
        self.images_dir = sanitize_folder_setting(&self.images_dir);
        self.wallpaper_target = WallpaperTarget::parse(&self.wallpaper_target)
            .unwrap_or_default()
            .as_str()
            .to_string();
        if !matches!(self.sampler.as_str(), "auto" | "euler" | "euler_a" | "heun" | "dpm2" | "dpm++2s_a" | "dpm++2m" | "dpm++2mv2" | "ipndm" | "ipndm_v" | "lcm" | "ddim_trailing" | "er_sde") {
            self.sampler = "auto".into();
        }
        if !matches!(self.scheduler.as_str(), "auto" | "discrete" | "karras" | "exponential" | "ays" | "gits" | "sgm_uniform" | "simple" | "normal" | "ddim_uniform" | "beta" | "kl_optimal") {
            self.scheduler = "auto".into();
        }
        self.rotation_interval_minutes = self.rotation_interval_minutes.clamp(1, 24 * 60 * 30);
        if !matches!(
            self.theme.as_str(),
            "system" | "light" | "dark" | "sepia" | "rose" | "slate" | "forest" | "ocean" | "aurora"
        ) {
            self.theme = "system".into();
        }
        if !matches!(self.language.as_str(), "auto" | "en" | "ru") {
            self.language = "auto".into();
        }
        self.history_limit = self.history_limit.clamp(0, 100_000);
        self.http_api_enabled = false; // optional feature disabled in this build
    }
}

/// Normalize a folder setting: trimmed; empty stays empty (default folder);
/// a non-empty value must be an absolute path of at most 1024 characters,
/// otherwise it is cleared back to the default.
fn sanitize_folder_setting(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.len() > 1024 || trimmed.contains('\0') || !Path::new(trimmed).is_absolute() {
        return String::new();
    }
    trimmed.to_string()
}

/// Parse a CPU core selection such as `0,2-5` into a bitmask where bit `i`
/// stands for logical CPU `i`. An empty string means "all cores" and yields
/// `Ok(0)`. Logical CPU indices must be below 64 (the Windows affinity mask
/// width used by the service).
pub fn parse_core_mask(spec: &str) -> Result<u64, String> {
    let mut mask = 0u64;
    let text = spec.trim();
    if text.is_empty() {
        return Ok(0);
    }
    for raw in text.split(',') {
        let part = raw.trim();
        if part.is_empty() {
            return Err(format!("Empty entry in CPU core list '{spec}'"));
        }
        let (start, end) = match part.split_once('-') {
            Some((a, b)) => (
                a.trim().parse::<u32>().map_err(|_| format!("Invalid CPU core '{part}'"))?,
                b.trim().parse::<u32>().map_err(|_| format!("Invalid CPU core '{part}'"))?,
            ),
            None => {
                let n = part.parse::<u32>().map_err(|_| format!("Invalid CPU core '{part}'"))?;
                (n, n)
            }
        };
        if start > end || end >= 64 {
            return Err(format!("CPU core range '{part}' is invalid (allowed indices: 0-63)"));
        }
        for i in start..=end {
            mask |= 1u64 << i;
        }
    }
    Ok(mask)
}

/// Format a core bitmask as a compact spec such as `0-2,4`. `0` formats as "".
pub fn core_mask_to_string(mask: u64) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut i = 0u32;
    while i < 64 {
        if mask & (1u64 << i) != 0 {
            let start = i;
            while i + 1 < 64 && mask & (1u64 << (i + 1)) != 0 {
                i += 1;
            }
            if start == i {
                parts.push(start.to_string());
            } else {
                parts.push(format!("{start}-{i}"));
            }
        }
        i += 1;
    }
    parts.join(",")
}

/// Bitmask used for quiet jobs: the lowest `quiet_threads` cores of the
/// selected set (or cores `0..quiet_threads` when no selection was made).
pub fn quiet_core_mask(spec: &str, quiet_threads: u32) -> u64 {
    let n = quiet_threads.clamp(1, 64);
    let base = parse_core_mask(spec).unwrap_or(0);
    if base == 0 {
        if n >= 64 {
            u64::MAX
        } else {
            (1u64 << n) - 1
        }
    } else {
        let mut out = 0u64;
        let mut picked = 0u32;
        let mut i = 0u32;
        while i < 64 && picked < n {
            if base & (1u64 << i) != 0 {
                out |= 1u64 << i;
                picked += 1;
            }
            i += 1;
        }
        out
    }
}

/// Holds the settings file location and provides atomic load/save.
#[derive(Clone, Debug)]
pub struct SettingsStore {
    pub path: PathBuf,
    settings: Settings,
}

impl SettingsStore {
    pub fn load() -> Self {
        Self::load_from(paths::settings_path())
    }

    pub fn load_from(path: PathBuf) -> Self {
        let mut store = Self {
            path,
            settings: Settings::default(),
        };
        if let Ok(text) = std::fs::read_to_string(&store.path) {
            match serde_json::from_str::<Settings>(&text) {
                Ok(mut s) => {
                    s.sanitize();
                    store.settings = s;
                }
                Err(e) => {
                    tracing::warn!("Failed to parse settings at {}: {e}; using defaults", store.path.display());
                    // Preserve the broken file for inspection instead of silently discarding it.
                    let backup = store.path.with_extension("json.broken");
                    let _ = std::fs::copy(&store.path, backup);
                }
            }
        }
        store
    }

    pub fn get(&self) -> &Settings {
        &self.settings
    }

    pub fn set(&mut self, mut new_settings: Settings) -> Result<(), String> {
        new_settings.sanitize();
        let json = serde_json::to_vec_pretty(&new_settings).map_err(|e| e.to_string())?;
        paths::atomic_write(&self.path, &json).map_err(|e| format!("Failed to save settings: {e}"))?;
        self.settings = new_settings;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_mask_parses_lists_and_ranges() {
        assert_eq!(parse_core_mask(""), Ok(0));
        assert_eq!(parse_core_mask("0"), Ok(1));
        assert_eq!(parse_core_mask("0,2-4"), Ok(0b11101));
        assert_eq!(core_mask_to_string(0b11101), "0,2-4");
        assert!(parse_core_mask("5-2").is_err());
        assert!(parse_core_mask("64").is_err());
        assert!(parse_core_mask("abc").is_err());
        assert!(parse_core_mask("0,").is_err());
    }

    #[test]
    fn quiet_cores_take_lowest_selected_cores() {
        // No selection: lowest N logical CPUs.
        assert_eq!(quiet_core_mask("", 2), 0b11);
        // Selection "2,4,6-7": the lowest 3 selected cores are 2, 4 and 6.
        assert_eq!(quiet_core_mask("2,4,6-7", 3), (1 << 2) | (1 << 4) | (1 << 6));
        // Asking for more than selected yields just the selected cores.
        assert_eq!(quiet_core_mask("4-5", 8), (1 << 4) | (1 << 5));
    }

    #[test]
    fn copy_imports_defaults_to_true_and_roundtrips_false() {
        let old: Settings = serde_json::from_str(r#"{"backend":"cpu"}"#).unwrap();
        assert!(old.copy_imports_to_library);
        let mut s = Settings::default();
        s.copy_imports_to_library = false;
        let json = serde_json::to_string(&s).unwrap();
        let back: Settings = serde_json::from_str(&json).unwrap();
        assert!(!back.copy_imports_to_library);
    }

    #[test]
    fn sanitize_normalizes_new_resource_fields() {
        let mut s = Settings::default();
        s.cpu_cores = "0, 2-3, 2".into();
        s.quiet_gpu_limit_mb = 999_999;
        s.away_minutes = 0;
        s.sanitize();
        assert_eq!(s.cpu_cores, "0,2-3");
        assert_eq!(s.quiet_gpu_limit_mb, 65536);
        assert_eq!(s.away_minutes, 1);

        let mut bad = Settings::default();
        bad.cpu_cores = "not-a-core".into();
        bad.sanitize();
        assert_eq!(bad.cpu_cores, "");
    }

    #[test]
    fn old_settings_files_load_with_defaults_for_new_fields() {
        let dir = std::env::temp_dir().join(format!("wai-settings-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let old = r#"{"backend":"cpu","quiet_mode":true,"cpu_threads":2}"#;
        std::fs::write(&path, old).unwrap();
        let store = SettingsStore::load_from(path.clone());
        let s = store.get();
        assert_eq!(s.backend, "cpu");
        assert!(s.quiet_mode);
        assert_eq!(s.cpu_cores, "");
        assert_eq!(s.away_minutes, Settings::default().away_minutes);
        assert_eq!(s.quiet_gpu_limit_mb, Settings::default().quiet_gpu_limit_mb);
        assert!(s.auto_fit_desktop);
        assert!(!s.upscale_to_desktop);
        assert!(!s.lock_generation_enabled);
        assert!(s.default_loras.is_empty());
        assert_eq!(s.language, "auto");
        assert_eq!(s.history_limit, 100);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sanitize_normalizes_language_and_history_limit() {
        let mut s = Settings::default();
        assert_eq!(s.language, "auto");
        assert_eq!(s.history_limit, 100);
        s.language = "de".into();
        s.history_limit = 999_999;
        s.sanitize();
        assert_eq!(s.language, "auto");
        assert_eq!(s.history_limit, 100_000);

        s.language = "ru".into();
        s.history_limit = 0;
        s.sanitize();
        assert_eq!(s.language, "ru");
        assert_eq!(s.history_limit, 0);

        s.language = "en".into();
        s.history_limit = 25;
        s.sanitize();
        assert_eq!(s.language, "en");
        assert_eq!(s.history_limit, 25);
    }

    #[test]
    fn sanitize_accepts_custom_themes_and_falls_back_for_unknown() {
        let mut s = Settings::default();
        assert_eq!(s.theme, "system");
        for theme in ["system", "light", "dark", "sepia", "rose", "slate", "forest", "ocean", "aurora"] {
            s.theme = theme.into();
            s.sanitize();
            assert_eq!(s.theme, theme, "theme {theme} should be preserved");
        }
        for bad in ["", "midnight", "SEPIA", "light ", "auto"] {
            s.theme = bad.into();
            s.sanitize();
            assert_eq!(s.theme, "system", "theme {bad:?} should fall back to system");
        }
        // Custom theme ids survive a save/load round trip.
        let mut saved = Settings::default();
        saved.theme = "aurora".into();
        let json = serde_json::to_string(&saved).unwrap();
        let back: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.theme, "aurora");
    }

    #[test]
    fn legacy_random_prompt_settings_keys_are_ignored_and_dropped_on_save() {
        let json = r#"{
            "hemisphere": "south",
            "season_override": "winter",
            "random_categories": ["Space", "custom:misty valley"],
            "random_custom_prompts": [{"category": "custom:forest", "prompt": "sunlit pines"}]
        }"#;
        let s: Settings = serde_json::from_str(json).unwrap();
        assert_eq!(s.hemisphere, "south");
        assert_eq!(s.season_override, "winter");
        // Prompt defaults remain the single fixed prompt pair.
        assert!(!s.prompt.trim().is_empty());
        assert!(!s.negative_prompt.trim().is_empty());
        let out = serde_json::to_string(&s).unwrap();
        assert!(!out.contains("random_categories"));
        assert!(!out.contains("random_custom_prompts"));
        assert!(!out.contains("custom:"));
    }

    #[test]
    fn sanitize_clamps_idle_gpu_and_preempt_fields() {
        let d = Settings::default();
        assert_eq!(d.idle_gpu_below, 20.0);
        assert!(d.preempt_enabled);
        assert!(d.preempt_on_user_activity);
        assert_eq!(d.preempt_max_cpu_percent, 35.0);
        assert_eq!(d.preempt_max_gpu_percent, 35.0);
        assert_eq!(d.preempt_min_free_ram_mb, 1024);
        assert_eq!(d.preempt_critical_free_ram_mb, 512);

        let mut s = Settings::default();
        s.idle_gpu_below = -5.0;
        s.preempt_max_cpu_percent = 150.0;
        s.preempt_max_gpu_percent = f32::NAN;
        s.preempt_min_free_ram_mb = 2_000_000;
        s.preempt_critical_free_ram_mb = 0;
        s.sanitize();
        assert_eq!(s.idle_gpu_below, 0.0);
        assert_eq!(s.preempt_max_cpu_percent, 100.0);
        assert_eq!(s.preempt_max_gpu_percent, 0.0);
        assert_eq!(s.preempt_min_free_ram_mb, 1_000_000);
        assert_eq!(s.preempt_critical_free_ram_mb, 0);

        s.idle_gpu_below = f32::NAN;
        s.preempt_max_cpu_percent = -1.0;
        s.preempt_max_gpu_percent = f32::INFINITY;
        s.sanitize();
        assert_eq!(s.idle_gpu_below, 0.0);
        assert_eq!(s.preempt_max_cpu_percent, 0.0);
        assert_eq!(s.preempt_max_gpu_percent, 100.0);
    }

    #[test]
    fn old_json_gets_new_idle_gpu_and_preempt_defaults() {
        let old: Settings = serde_json::from_str(r#"{"backend":"cpu","idle_cpu_below":12.5}"#).unwrap();
        let d = Settings::default();
        assert_eq!(old.idle_cpu_below, 12.5);
        assert_eq!(old.idle_gpu_below, 20.0);
        assert_eq!(old.idle_gpu_below, d.idle_gpu_below);
        assert!(old.preempt_enabled);
        assert!(old.preempt_on_user_activity);
        assert_eq!(old.preempt_max_cpu_percent, 35.0);
        assert_eq!(old.preempt_max_gpu_percent, 35.0);
        assert_eq!(old.preempt_min_free_ram_mb, 1024);
        assert_eq!(old.preempt_critical_free_ram_mb, 512);
        assert_eq!(old.preempt_enabled, d.preempt_enabled);
        assert_eq!(old.preempt_on_user_activity, d.preempt_on_user_activity);
        assert_eq!(old.preempt_max_cpu_percent, d.preempt_max_cpu_percent);
        assert_eq!(old.preempt_max_gpu_percent, d.preempt_max_gpu_percent);
        assert_eq!(old.preempt_min_free_ram_mb, d.preempt_min_free_ram_mb);
        assert_eq!(old.preempt_critical_free_ram_mb, d.preempt_critical_free_ram_mb);

        // Roundtrip with explicit values.
        let mut s = Settings::default();
        s.idle_gpu_below = 5.0;
        s.preempt_enabled = false;
        s.preempt_on_user_activity = false;
        s.preempt_max_cpu_percent = 10.0;
        s.preempt_max_gpu_percent = 11.0;
        s.preempt_min_free_ram_mb = 2048;
        s.preempt_critical_free_ram_mb = 256;
        let json = serde_json::to_string(&s).unwrap();
        for key in [
            "idle_gpu_below",
            "preempt_enabled",
            "preempt_on_user_activity",
            "preempt_max_cpu_percent",
            "preempt_max_gpu_percent",
            "preempt_min_free_ram_mb",
            "preempt_critical_free_ram_mb",
        ] {
            assert!(json.contains(key), "missing key {key}");
        }
        let back: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.idle_gpu_below, 5.0);
        assert!(!back.preempt_enabled);
        assert!(!back.preempt_on_user_activity);
        assert_eq!(back.preempt_max_cpu_percent, 10.0);
        assert_eq!(back.preempt_max_gpu_percent, 11.0);
        assert_eq!(back.preempt_min_free_ram_mb, 2048);
        assert_eq!(back.preempt_critical_free_ram_mb, 256);
    }

    #[test]
    fn sanitize_normalizes_default_loras() {
        let mut s = Settings::default();
        s.default_loras = vec![
            LoraRef { lora_id: "a".into(), path: String::new(), weight: 9.0 },
            LoraRef { lora_id: "".into(), path: "".into(), weight: 1.0 },
            LoraRef { lora_id: "b".into(), path: String::new(), weight: f32::NAN },
            LoraRef { lora_id: "c".into(), path: String::new(), weight: -2.5 },
        ];
        s.sanitize();
        assert_eq!(s.default_loras.len(), 3);
        assert_eq!(s.default_loras[0].weight, 4.0);
        assert_eq!(s.default_loras[1].weight, 1.0);
        assert_eq!(s.default_loras[2].weight, -2.5);
    }
}
