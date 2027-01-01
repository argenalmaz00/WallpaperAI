use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Maximum prompt or negative prompt length in UTF-8 bytes (matches the GUI).
pub const MAX_PROMPT_BYTES: usize = 8000;

pub fn now_rfc3339() -> String {
    chrono::Local::now().to_rfc3339()
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Backend {
    Auto,
    Cpu,
    Cuda,
    Vulkan,
}

impl Default for Backend {
    fn default() -> Self {
        Backend::Auto
    }
}

impl Backend {
    pub fn as_str(&self) -> &'static str {
        match self {
            Backend::Auto => "auto",
            Backend::Cpu => "cpu",
            Backend::Cuda => "cuda",
            Backend::Vulkan => "vulkan",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "cpu" => Backend::Cpu,
            "cuda" => Backend::Cuda,
            "vulkan" => Backend::Vulkan,
            _ => Backend::Auto,
        }
    }

    /// Name of the engine sub-directory (`engines/<key>/`) providing this backend.
    pub fn engine_key(&self) -> &'static str {
        match self {
            Backend::Auto => "auto",
            Backend::Cpu => "cpu",
            Backend::Cuda => "cuda",
            Backend::Vulkan => "vulkan",
        }
    }
}

/// How the inference engine decodes latents through the VAE.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VaeDecodeMode {
    /// Tile VAE decode only when needed: quiet jobs and outputs above 1 MP.
    Auto,
    /// Always request tiled VAE decode (lowest peak memory).
    Tiled,
    /// Prefer full-frame VAE decode for non-quiet jobs; quiet mode still tiles
    /// to keep peak memory safe.
    Full,
}

impl Default for VaeDecodeMode {
    fn default() -> Self {
        Self::Auto
    }
}

impl VaeDecodeMode {
    /// Parse a UI/CLI value (`auto`/empty, `tiled`/`always`, `full`/`off`).
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "auto" => Some(Self::Auto),
            "tiled" | "always" => Some(Self::Tiled),
            "full" | "off" => Some(Self::Full),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Tiled => "tiled",
            Self::Full => "full",
        }
    }
}

/// A compute device dynamically enumerated by an inference engine build.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct DeviceInfo {
    /// Normalized id used in settings, e.g. `cpu`, `cuda0`, `vulkan0`.
    pub id: String,
    /// Raw name returned by the engine, e.g. `CUDA0`.
    pub name: String,
    pub description: String,
    /// `cpu`, `cuda`, `vulkan` ...
    pub backend: String,
    pub free_bytes: u64,
    pub total_bytes: u64,
    /// True when the loaded engine build exposing this device is present on disk.
    pub available: bool,
    /// Human readable explanation when the device cannot be used.
    pub unavailable_reason: String,
}

/// Destination for applying a wallpaper image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WallpaperTarget {
    Desktop,
    Lock,
    Both,
}

impl Default for WallpaperTarget {
    fn default() -> Self {
        Self::Desktop
    }
}

impl WallpaperTarget {
    /// Parse `desktop`, `lock` or `both` (trimmed, case-insensitive).
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "desktop" => Some(Self::Desktop),
            "lock" => Some(Self::Lock),
            "both" => Some(Self::Both),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Desktop => "desktop",
            Self::Lock => "lock",
            Self::Both => "both",
        }
    }

    pub fn applies_desktop(self) -> bool {
        matches!(self, Self::Desktop | Self::Both)
    }

    pub fn applies_lock(self) -> bool {
        matches!(self, Self::Lock | Self::Both)
    }
}

/// Effective apply destination: a valid explicit override wins, otherwise the
/// global settings target is used, falling back to `desktop` when invalid.
pub fn resolve_wallpaper_target(override_target: Option<&str>, settings_target: &str) -> WallpaperTarget {
    override_target
        .and_then(WallpaperTarget::parse)
        .or_else(|| WallpaperTarget::parse(settings_target))
        .unwrap_or_default()
}

#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
pub struct GenerationParams {
    pub prompt: String,
    #[serde(default)]
    pub negative_prompt: String,
    /// Empty = use the default model from settings.
    #[serde(default)]
    pub model_id: String,
    pub width: u32,
    pub height: u32,
    pub steps: u32,
    pub cfg_scale: f32,
    /// -1 = random seed chosen by the engine.
    pub seed: i64,
    #[serde(default = "default_auto")]
    pub sampler: String,
    #[serde(default = "default_auto")]
    pub scheduler: String,
    /// Optional per-job override of the backend (`cpu`, `cuda`, `vulkan`).
    #[serde(default)]
    pub backend: Option<String>,
    /// Optional per-job override of the device id (`cuda0`, `vulkan0`, `cpu`).
    #[serde(default)]
    pub device: Option<String>,
    /// Run with quiet-mode restrictions (reduced threads, low priority).
    #[serde(default)]
    pub quiet: bool,
    /// Apply the resulting image as wallpaper.
    #[serde(default)]
    pub auto_apply: bool,
    /// Apply destination override: `desktop`, `lock` or `both`. Empty or
    /// invalid falls back to the global settings target at completion time.
    #[serde(default)]
    pub wallpaper_target: String,
    /// `manual`, `schedule:<id>`, `retry` ...
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub schedule_id: Option<String>,
    /// True when the user explicitly asked for this run (e.g. "Run now" on a
    /// schedule). Manual runs keep their schedule metadata/options, but are
    /// not background work: they bypass automatic pre-run conditions, are
    /// never preempted/paused by the scheduler or paused on battery, and stay
    /// untouched when the interactive user changes.
    #[serde(default)]
    pub manual: bool,
    /// LoRA adapters applied to this generation (in order).
    #[serde(default)]
    pub loras: Vec<LoraRef>,
    /// When true the service merges the LoRAs inherited by the resolved model
    /// (model bindings) into `loras` before the job is queued. Explicit LoRA
    /// entries in `loras` win when the same adapter is listed twice.
    #[serde(default)]
    pub use_model_loras: bool,
    /// Optional per-job VAE override for decoding.
    ///
    /// * `None` — follow the global `settings.vae_path` when non-empty,
    ///   otherwise use the model's built-in VAE.
    /// * `Some("")` / whitespace — explicitly use the model's built-in VAE,
    ///   ignoring the global setting.
    /// * `Some(path)` — use this VAE file instead of the model's built-in VAE.
    ///
    /// Resolve it with [`GenerationParams::effective_vae_path`]; an empty path
    /// is never sent to the engine as a VAE override.
    #[serde(default)]
    pub vae_path: Option<String>,
    /// VAE decode/tiling mode (`auto` by default).
    #[serde(default)]
    pub vae_decode: VaeDecodeMode,
    /// Fit the generated image exactly to the desktop resolution (centre
    /// cover-crop + resize, never stretched). `target_width/height` are filled
    /// by the service from the primary monitor when left at 0.
    #[serde(default)]
    pub fit_to_desktop: bool,
    /// Allow Lanczos3 upscaling when the generated image is smaller than the
    /// desktop target. Without it only downscaling/cropping is applied and the
    /// desktop "fill" wallpaper mode scales the matching-aspect result.
    #[serde(default)]
    pub allow_upscale: bool,
    #[serde(default)]
    pub target_width: u32,
    #[serde(default)]
    pub target_height: u32,
}

fn default_auto() -> String {
    "auto".to_string()
}

/// Reference to a LoRA adapter selected for a job/settings/schedule.
/// `lora_id` points to a library record; `path` is filled (or supplied) with
/// the absolute file path that is handed to the inference engine.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct LoraRef {
    #[serde(default)]
    pub lora_id: String,
    #[serde(default)]
    pub path: String,
    #[serde(default = "default_lora_weight")]
    pub weight: f32,
}

fn default_lora_weight() -> f32 {
    1.0
}

impl LoraRef {
    pub fn new(lora_id: impl Into<String>, weight: f32) -> Self {
        Self {
            lora_id: lora_id.into(),
            path: String::new(),
            weight,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if !self.weight.is_finite() || self.weight < -4.0 || self.weight > 4.0 {
            return Err("LoRA weight must be between -4.0 and 4.0".into());
        }
        if self.lora_id.trim().is_empty() && self.path.trim().is_empty() {
            return Err("LoRA reference has neither an id nor a path".into());
        }
        Ok(())
    }
}

/// A LoRA adapter file registered in the library.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct LoraRecord {
    pub id: String,
    pub name: String,
    pub file_name: String,
    pub path: String,
    pub size_bytes: u64,
    /// `unverified`, `ready`, `missing`, `unsupported`
    pub status: String,
    pub message: String,
    pub added_at: String,
}

/// Validate an optional VAE path override string (not whether the file exists;
/// the service checks explicit overrides on enqueue and the engine at load).
fn validate_vae_path_override(vae_path: &Option<String>) -> Result<(), String> {
    if let Some(path) = vae_path {
        if path.contains('\0') {
            return Err("VAE path must not contain NUL characters".into());
        }
        if path.len() > 4096 {
            return Err("VAE path is too long (max 4096 characters)".into());
        }
    }
    Ok(())
}

impl GenerationParams {
    /// Resolve the VAE file path handed to the inference engine, if any.
    ///
    /// Returns `None` when the model's built-in VAE should be used. `None` in
    /// [`Self::vae_path`] falls back to the global `settings.vae_path`; an
    /// explicit empty/whitespace override disables that fallback and selects
    /// the built-in VAE. Empty paths are never returned as `Some("")`.
    pub fn effective_vae_path(&self, global_vae_path: &str) -> Option<String> {
        let chosen = match self.vae_path.as_deref() {
            Some(v) => v.trim(),
            None => global_vae_path.trim(),
        };
        if chosen.is_empty() {
            None
        } else {
            Some(chosen.to_string())
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.loras.len() > 16 {
            return Err("At most 16 LoRA adapters can be attached to one generation".into());
        }
        for l in &self.loras {
            l.validate()?;
        }
        validate_vae_path_override(&self.vae_path)?;
        if self.fit_to_desktop && (self.target_width > 0 || self.target_height > 0) {
            if self.target_width < 64 || self.target_height < 64 {
                return Err("Desktop target size must be at least 64x64".into());
            }
            if self.target_width > 16384 || self.target_height > 16384 {
                return Err("Desktop target size is too large (max 16384x16384)".into());
            }
        }
        if self.prompt.trim().is_empty() {
            return Err("Prompt must not be empty".into());
        }
        if self.prompt.len() > MAX_PROMPT_BYTES || self.negative_prompt.len() > MAX_PROMPT_BYTES {
            return Err("Prompt is too long (max 8000 characters)".into());
        }
        if self.width < 64 || self.height < 64 {
            return Err("Image size must be at least 64x64".into());
        }
        if self.width > 8192 || self.height > 8192 {
            return Err("Image size is too large (max 8192x8192)".into());
        }
        if self.width % 8 != 0 || self.height % 8 != 0 {
            return Err("Width and height must be multiples of 8".into());
        }
        if self.steps == 0 || self.steps > 150 {
            return Err("Steps must be between 1 and 150".into());
        }
        if !self.cfg_scale.is_finite() || self.cfg_scale < 0.0 || self.cfg_scale > 30.0 {
            return Err("CFG scale must be between 0 and 30".into());
        }
        if self.width.saturating_mul(self.height) > 4096 * 4096 {
            return Err("Resolution is too large: memory requirements would be excessive".into());
        }
        Ok(())
    }

    /// True for background-style work (quiet jobs, schedules, idle and tray
    /// generation). These jobs are cancelled when another user signs in, are
    /// subject to the full-power boost while the user is away/locked, and are
    /// the only jobs that raise desktop notifications: ordinary manual
    /// generation in the open GUI window stays silent.
    pub fn is_background(&self) -> bool {
        !self.manual
            && (self.quiet
                || self.source.starts_with("schedule")
                || self.source == "idle"
                || self.source == "lock"
                || self.source == "tray")
    }

    /// Estimate of the working memory (MiB) needed *in addition to* the model
    /// file for a generation on the given backend category.
    ///
    /// The engine always runs with `auto_fit` (graph splitting + weight
    /// offload) and tiles the VAE for quiet jobs and large images, so the
    /// working set is the activation/workspace peak before/after those
    /// reductions rather than the old non-tiled estimate:
    /// * GPU: ~1 MiB per 1024 pixels plus 1024 MiB runtime/context overhead
    ///   (512x512 -> 1280 MiB, 1920x1080 -> 3049 MiB). Model weights are not
    ///   included here; whatever does not fit in free VRAM is offloaded to
    ///   host RAM and accounted for separately by the service.
    /// * CPU: ~1 MiB per 512 pixels plus 512 MiB runtime overhead
    ///   (512x512 -> 1024 MiB, 1920x1080 -> 4562 MiB). The weights are added
    ///   in [`Self::estimated_total_memory_mb`].
    ///
    /// Used for pre-flight checks; the engine remains authoritative.
    pub fn estimated_runtime_memory_mb(&self, on_gpu: bool) -> u64 {
        let pixels = (self.width as u64) * (self.height as u64);
        if on_gpu {
            pixels / 1024 + 1024
        } else {
            pixels / 512 + 512
        }
    }

    /// Full memory estimate including the model weights in MiB.
    pub fn estimated_total_memory_mb(&self, model_size_bytes: u64, on_gpu: bool) -> u64 {
        let weights = model_size_bytes / (1024 * 1024);
        self.estimated_runtime_memory_mb(on_gpu) + weights
    }

    /// Rough memory estimate in MiB for the UNet/VAE working set, used only to
    /// warn the user and to refuse obviously incompatible configurations.
    /// The real requirement depends on the model architecture, quantization
    /// and backend; the engine reports actual errors when memory runs out.
    pub fn estimated_memory_mb(&self, model_size_bytes: u64, on_gpu: bool) -> u64 {
        self.estimated_total_memory_mb(model_size_bytes, on_gpu)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PromptPreset {
    pub id: String,
    pub name: String,
    pub prompt: String,
    #[serde(default)]
    pub negative_prompt: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ModelRecord {
    pub id: String,
    pub file_name: String,
    pub path: String,
    pub size_bytes: u64,
    /// Model family name reported by the engine probe (e.g. `SD1.x`), or empty if unknown.
    pub family: String,
    /// `ready`, `unsupported`, `missing`
    pub status: String,
    pub message: String,
    pub added_at: String,
    pub is_default: bool,
    /// LoRA adapters inherited by this model (stored weights, `path` is empty).
    #[serde(default)]
    pub loras: Vec<LoraRef>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Queued,
    Running,
    Completed,
    Failed,
    Cancelled,
    Interrupted,
}

impl JobStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            JobStatus::Queued => "queued",
            JobStatus::Running => "running",
            JobStatus::Completed => "completed",
            JobStatus::Failed => "failed",
            JobStatus::Cancelled => "cancelled",
            JobStatus::Interrupted => "interrupted",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s {
            "queued" => JobStatus::Queued,
            "running" => JobStatus::Running,
            "completed" => JobStatus::Completed,
            "failed" => JobStatus::Failed,
            "cancelled" => JobStatus::Cancelled,
            _ => JobStatus::Interrupted,
        }
    }
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            JobStatus::Completed
                | JobStatus::Failed
                | JobStatus::Cancelled
                | JobStatus::Interrupted
        )
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Job {
    pub id: String,
    pub status: JobStatus,
    pub priority: i32,
    pub params: GenerationParams,
    pub created_at: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub error: Option<String>,
    pub image_path: Option<String>,
    pub history_id: Option<String>,
    pub attempts: u32,
    // Transient progress fields (persisted best-effort).
    #[serde(default)]
    pub stage: String,
    #[serde(default)]
    pub progress_step: u32,
    #[serde(default)]
    pub progress_total: u32,
    #[serde(default)]
    pub elapsed_ms: u64,
    #[serde(default)]
    pub worker_pid: Option<u32>,
    /// Why a paused background job is waiting. Stable category keys:
    /// `user-active`, `scheduler-paused`, `battery`, `external-cpu`,
    /// `external-gpu`, `low-ram`.
    #[serde(default)]
    pub wait_reasons: Vec<String>,
    /// Real pipeline stage (for example `sampling`, `vae_decode`) at the
    /// moment the job was paused, so the UI can show where it stopped.
    #[serde(default)]
    pub stage_before_pause: String,
    /// The user explicitly chose to continue this paused job anyway:
    /// non-resource waiting conditions no longer pause it again for the rest
    /// of this job's lifetime, while hard memory safety guards still apply.
    #[serde(default)]
    pub resume_override: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HistoryRecord {
    pub id: String,
    pub job_id: String,
    pub prompt: String,
    pub negative_prompt: String,
    pub model_id: String,
    pub model_name: String,
    pub backend: String,
    pub device: String,
    pub seed: i64,
    pub width: u32,
    pub height: u32,
    pub steps: u32,
    pub cfg_scale: f32,
    pub sampler: String,
    pub created_at: String,
    pub image_path: String,
    pub duration_ms: u64,
    pub status: String,
    pub error: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HistoryQuery {
    #[serde(default)]
    pub text: String,
    #[serde(default = "default_limit")]
    pub limit: u32,
    #[serde(default)]
    pub offset: u32,
}

fn default_limit() -> u32 {
    100
}

/// One entry in a schedule's random prompt list.
#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
pub struct SchedulePrompt {
    /// Prompt text; must be non-empty (trimmed) when the schedule is saved.
    #[serde(default)]
    pub prompt: String,
    /// Optional negative prompt override for this entry (empty = fall back to
    /// the schedule's then the global negative prompt).
    #[serde(default)]
    pub negative_prompt: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ScheduleParams {
    /// `YYYY-MM-DD` for one-time schedules.
    pub date: String,
    /// `HH:MM` (24h local time).
    pub time: String,
    /// ISO weekdays, 1 = Monday .. 7 = Sunday.
    pub weekdays: Vec<u32>,
    /// `auto` or `spring` / `summer` / `autumn` / `winter`.
    pub season: String,
    /// Interval between runs for `interval` schedules.
    pub interval_minutes: u32,
    /// Legacy random prompt categories from older schedule rows. Accepted on
    /// deserialization and migrated by `Schedule::normalize_legacy_prompts`
    /// (custom entries become `prompt_list` entries, built-in categories are
    /// dropped); never serialized back into `params_json`.
    #[serde(default, skip_serializing)]
    pub categories: Vec<String>,
    /// Random prompt list for this schedule. Empty = use the fixed
    /// `Schedule.prompt`; non-empty = each run picks one entry uniformly at
    /// random. Applies to every timing mode.
    #[serde(default)]
    pub prompt_list: Vec<SchedulePrompt>,
    pub quiet: bool,
    pub apply_wallpaper: bool,
    /// Per-schedule apply destination override: `desktop`, `lock` or `both`.
    /// None/empty = use the current global settings target at run time.
    #[serde(default)]
    pub wallpaper_target: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub steps: Option<u32>,
    pub seed: Option<i64>,
    pub cfg_scale: Option<f32>,
    pub sampler: Option<String>,
    /// Legacy fixed prompt for random mode from older schedule rows. Migrated
    /// into `Schedule.prompt` by `Schedule::normalize_legacy_prompts` and never
    /// serialized back into `params_json`.
    #[serde(default, skip_serializing)]
    pub custom_prompt: Option<String>,
    /// Inference backend for runs of this schedule: None = use the global
    /// setting, `auto` = engine preference (installed GPU build first), or
    /// `cpu` / `vulkan` / `cuda`.
    #[serde(default)]
    pub backend: Option<String>,
    /// Optional model override (model id); None = settings default model.
    #[serde(default)]
    pub model_id: Option<String>,
    /// Optional LoRA overrides. None = use the global default LoRAs; an empty
    /// list disables LoRAs for this schedule.
    #[serde(default)]
    pub loras: Option<Vec<LoraRef>>,
    /// Optional per-schedule VAE override, same semantics as
    /// [`GenerationParams::vae_path`] (`None` = global/built-in fallback,
    /// `Some("")` = model built-in VAE, `Some(path)` = custom VAE file).
    #[serde(default)]
    pub vae_path: Option<String>,
    /// Per-schedule VAE decode/tiling mode (`auto` by default).
    #[serde(default)]
    pub vae_decode: VaeDecodeMode,
    /// Pre-run condition: only start while the interactive desktop has been
    /// idle for at least `min_idle_minutes` (or the global idle minutes).
    #[serde(default)]
    pub require_idle: bool,
    #[serde(default)]
    pub min_idle_minutes: Option<u32>,
    /// Pre-run condition: only start while the desktop is locked.
    #[serde(default)]
    pub require_locked: bool,
    /// Pre-run condition: only start while system CPU usage is at or below
    /// this percentage (0 = no CPU check).
    #[serde(default)]
    pub max_cpu_percent: f32,
    /// Pre-run condition: only start while GPU usage is at or below this
    /// percentage (0 = no GPU check).
    #[serde(default)]
    pub max_gpu_percent: f32,
    /// Pre-run condition: only start while at least this much RAM is free in MB
    /// (0 = no RAM check).
    #[serde(default)]
    pub min_free_ram_mb: u64,
}

impl ScheduleParams {
    /// Normalize the wallpaper target: trim valid values and clear empty or
    /// invalid overrides to `None` (which follows the global setting).
    pub fn sanitize(&mut self) {
        self.wallpaper_target = self
            .wallpaper_target
            .take()
            .and_then(|v| WallpaperTarget::parse(&v).map(|t| t.as_str().to_string()));
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Schedule {
    pub id: String,
    pub name: String,
    /// `once`, `daily`, `weekly`, `seasonal`, `interval`, `idle` (legacy
    /// `random` rows are migrated to `interval` by `normalize_legacy`)
    pub mode: String,
    pub enabled: bool,
    pub prompt: String,
    pub negative_prompt: String,
    pub params: ScheduleParams,
    pub next_run_at: Option<String>,
    pub last_run_at: Option<String>,
    pub created_at: String,
}

impl Schedule {
    /// Migrate legacy random-mode prompt fields (`params.custom_prompt` and
    /// `params.categories`, including `custom:<text>` entries) to the
    /// per-schedule prompt model.
    ///
    /// - For `mode == "random"` with an empty `prompt`, a non-empty
    ///   `custom_prompt` becomes the fixed `prompt` (categories are ignored).
    /// - Otherwise, when the prompt list is empty, `custom:<text>` entries in
    ///   `categories` become `prompt_list` entries with a trimmed non-empty
    ///   text; built-in category names are dropped.
    /// - The legacy fields are always cleared, so the migration is idempotent
    ///   and they are never written back to the database.
    pub fn normalize_legacy_prompts(&mut self) {
        let params = &mut self.params;
        if self.mode == "random" && self.prompt.trim().is_empty() {
            let legacy_custom = params
                .custom_prompt
                .clone()
                .filter(|p| !p.trim().is_empty());
            if let Some(custom) = legacy_custom {
                self.prompt = custom;
            } else if params.prompt_list.is_empty() {
                let mut migrated = Vec::new();
                for raw in &params.categories {
                    if let Some(rest) = raw.trim().strip_prefix("custom:") {
                        let text = rest.trim();
                        if !text.is_empty() {
                            migrated.push(SchedulePrompt {
                                prompt: text.to_string(),
                                negative_prompt: String::new(),
                            });
                        }
                    }
                }
                params.prompt_list = migrated;
            }
        }
        params.categories.clear();
        params.custom_prompt = None;
    }

    /// Apply all migrations for schedule rows created by older versions:
    /// legacy prompt fields and the removed `random` timing mode (which now
    /// maps to `interval`; random prompt choice is represented by
    /// `params.prompt_list`).
    pub fn normalize_legacy(&mut self) {
        self.normalize_legacy_prompts();
        if self.mode == "random" {
            self.mode = "interval".into();
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        let mode = self.mode.as_str();
        if !matches!(mode, "once" | "daily" | "weekly" | "seasonal" | "interval" | "idle") {
            return Err(format!("Unknown schedule mode: {}", self.mode));
        }
        if self.name.trim().is_empty() {
            return Err("Schedule name must not be empty".into());
        }
        let needs_time = matches!(mode, "once" | "daily" | "weekly");
        if needs_time && !valid_hhmm(&self.params.time) {
            return Err("Time must be in HH:MM format".into());
        }
        if mode == "once" && chrono::NaiveDate::parse_from_str(&self.params.date, "%Y-%m-%d").is_err() {
            return Err("Date must be in YYYY-MM-DD format".into());
        }
        if mode == "weekly" && self.params.weekdays.is_empty() {
            return Err("Select at least one weekday".into());
        }
        if mode == "interval" && self.params.interval_minutes == 0 {
            return Err("Interval must be at least 1 minute".into());
        }
        if let Some(b) = self.params.backend.as_deref() {
            let b = b.trim().to_ascii_lowercase();
            if !b.is_empty() && !matches!(b.as_str(), "auto" | "cpu" | "cuda" | "vulkan") {
                return Err(format!("Unknown backend for schedule: {b}"));
            }
        }
        if let Some(target) = self
            .params
            .wallpaper_target
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
        {
            if WallpaperTarget::parse(target).is_none() {
                return Err(format!(
                    "Unknown wallpaper target for schedule: {target} (expected desktop, lock or both)"
                ));
            }
        }
        if let Some(loras) = &self.params.loras {
            if loras.len() > 16 {
                return Err("At most 16 LoRA adapters can be attached to a schedule".into());
            }
            for l in loras {
                l.validate()?;
            }
        }
        validate_vae_path_override(&self.params.vae_path)?;
        if !self.params.max_cpu_percent.is_finite()
            || self.params.max_cpu_percent < 0.0
            || self.params.max_cpu_percent > 100.0
        {
            return Err("CPU condition must be between 0 and 100 percent".into());
        }
        if !self.params.max_gpu_percent.is_finite()
            || self.params.max_gpu_percent < 0.0
            || self.params.max_gpu_percent > 100.0
        {
            return Err("GPU condition must be between 0 and 100 percent".into());
        }
        if self.params.min_idle_minutes == Some(0) {
            return Err("Minimum idle minutes must be at least 1".into());
        }
        if !self.params.prompt_list.is_empty() {
            for (idx, entry) in self.params.prompt_list.iter().enumerate() {
                if entry.prompt.trim().is_empty() {
                    return Err(format!("Prompt list entry {} is empty", idx + 1));
                }
                if entry.prompt.len() > MAX_PROMPT_BYTES {
                    return Err(format!(
                        "Prompt list entry {} prompt is too long (max 8000 characters)",
                        idx + 1
                    ));
                }
                if entry.negative_prompt.len() > MAX_PROMPT_BYTES {
                    return Err(format!(
                        "Prompt list entry {} negative prompt is too long (max 8000 characters)",
                        idx + 1
                    ));
                }
            }
        } else if mode != "seasonal" && self.prompt.trim().is_empty() {
            return Err("Prompt must not be empty".into());
        }
        if mode == "once" {
            if let (Ok(d), true) = (
                chrono::NaiveDate::parse_from_str(&self.params.date, "%Y-%m-%d"),
                valid_hhmm(&self.params.time),
            ) {
                let parts: Vec<u32> = self.params.time.split(':').filter_map(|p| p.parse().ok()).collect();
                if parts.len() == 2 {
                    if let Some(dt) = d.and_hms_opt(parts[0], parts[1], 0) {
                        let local = dt.and_local_timezone(chrono::Local).earliest();
                        if let Some(local) = local {
                            if local < chrono::Local::now() - chrono::Duration::seconds(5) {
                                return Err("The selected date/time is in the past".into());
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

fn valid_hhmm(s: &str) -> bool {
    let mut it = s.split(':');
    let (Some(h), Some(m), None) = (it.next(), it.next(), it.next()) else {
        return false;
    };
    matches!((h.parse::<u32>(), m.parse::<u32>()), (Ok(h), Ok(m)) if h < 24 && m < 60)
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct JobProgress {
    pub stage: String,
    pub step: u32,
    pub total_steps: u32,
    pub elapsed_ms: u64,
    pub percent: Option<f32>,
    pub eta_ms: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct WorkerStatus {
    pub alive: bool,
    pub pid: Option<u32>,
    pub restarts: u32,
    pub stage: String,
    pub loaded_model: Option<String>,
    pub engine_dir: Option<String>,
    pub last_error: Option<String>,
    /// Windows session the inference worker runs in (set when the service
    /// launched it into an interactive user session).
    #[serde(default)]
    pub session_id: Option<u32>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct WallpaperStatus {
    pub last_applied_path: Option<String>,
    pub last_applied_at: Option<String>,
    pub pending: bool,
    pub agent_last_seen: Option<String>,
    pub last_error: Option<String>,
}

/// Why an enabled schedule whose run is due has not started yet.
#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
pub struct ScheduleWaitReason {
    pub schedule_id: String,
    /// Stable reason category: `locked`, `idle`, `cpu`, `gpu`,
    /// `gpu-unavailable`, `ram`, `busy`, `battery`, `memory`, `paused`,
    /// `no-user` or `other`.
    #[serde(default)]
    pub key: String,
    /// Concrete scheduler explanation, including measured values when relevant.
    #[serde(default)]
    pub detail: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct ServiceStatus {
    pub version: String,
    pub uptime_secs: u64,
    pub worker: WorkerStatus,
    pub active_job: Option<Job>,
    pub queued_jobs: Vec<Job>,
    pub scheduler_paused: bool,
    pub wallpaper: WallpaperStatus,
    pub last_completed_job: Option<Job>,
    pub device_summary: String,
    pub model_summary: String,
    pub service_host: String,
    /// True while the per-user desktop agent has polled recently.
    #[serde(default)]
    pub agent_online: bool,
    /// User name of the active interactive console session ("" when nobody is signed in).
    #[serde(default)]
    pub active_user: String,
    /// Session id of the active interactive console session, when known.
    #[serde(default)]
    pub active_session: Option<u32>,
    /// True when the interactive desktop is locked.
    #[serde(default)]
    pub session_locked: bool,
    /// True when background jobs are currently boosted to full power
    /// (user away or desktop locked) after passing all resource checks.
    #[serde(default)]
    pub full_power_background: bool,
    /// Short explanation of the current power policy, e.g. "user active" or "desktop locked".
    #[serde(default)]
    pub presence_detail: String,
    /// Pre-run condition wait reasons for enabled schedules whose next run is
    /// due now but blocked by a condition. Empty when nothing is waiting.
    #[serde(default)]
    pub schedule_waits: Vec<ScheduleWaitReason>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct SystemMetrics {
    pub cpu_percent: f32,
    pub total_ram_mb: u64,
    pub avail_ram_mb: u64,
    pub on_battery: bool,
    pub battery_percent: Option<u8>,
    pub idle_secs: u64,
    pub logical_cpus: u32,
}

/// Resource usage of the Wallpaper AI backend itself (the service process and
/// the inference worker), not whole-PC load. Used by the bottom monitor bar.
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct AppMetrics {
    /// Service process id.
    #[serde(default)]
    pub service_pid: u32,
    /// Inference worker process id while running.
    #[serde(default)]
    pub worker_pid: Option<u32>,
    /// CPU usage of the backend processes, percent of total machine CPU capacity.
    #[serde(default)]
    pub cpu_percent: f32,
    /// Working set (RAM) of the backend processes, MB.
    #[serde(default)]
    pub ram_used_mb: u64,
    /// Private/commit memory of the backend processes, MB.
    #[serde(default)]
    pub ram_private_mb: u64,
    /// Size of the application data directory (models, images, logs, DB), MB.
    #[serde(default)]
    pub disk_used_mb: u64,
    /// Disk read rate of the backend processes, KB/s.
    #[serde(default)]
    pub disk_read_kbps: f64,
    /// Disk write rate of the backend processes, KB/s.
    #[serde(default)]
    pub disk_write_kbps: f64,
    /// GPU utilization of the backend processes from Windows GPU Engine
    /// performance counters, percent; None when the counters are unavailable.
    #[serde(default)]
    pub gpu_percent: Option<f32>,
    /// Short note about the GPU measurement (e.g. "unavailable").
    #[serde(default)]
    pub gpu_note: String,
    /// Effective inference backend, e.g. "cpu".
    #[serde(default)]
    pub backend: String,
    #[serde(default)]
    pub sampled_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct MonitorInfo {
    pub id: String,
    pub name: String,
    pub width: i32,
    pub height: i32,
    pub primary: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum WallpaperActionKind {
    /// Apply `path` to the given monitor (empty id = all monitors).
    Apply { path: String, monitor_id: String, fit: String },
    /// Apply `path` to the Windows lock screen only (desktop untouched).
    ApplyLockScreen { path: String },
    /// Restore a previously captured wallpaper layout (per-monitor paths; empty path = clear).
    Restore { paths: BTreeMap<String, String>, fit: String },
    /// Show a Windows notification in the user session. Completion
    /// notifications also carry a preview image and/or an undo action button;
    /// older senders simply omit the optional fields.
    Notify {
        title: String,
        body: String,
        /// Optional absolute path to a local image shown as the toast preview.
        #[serde(default)]
        image_path: Option<String>,
        /// Localized label of the "undo apply" action button; `None` hides it.
        #[serde(default)]
        undo_label: Option<String>,
        /// Localized label of the "set wallpaper" action button; `None` hides it.
        #[serde(default)]
        apply_label: Option<String>,
        /// Job id whose generated image should be applied when the "set
        /// wallpaper" action button is clicked.
        #[serde(default)]
        apply_job_id: Option<String>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WallpaperAction {
    pub id: String,
    pub kind: WallpaperActionKind,
    pub created_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct AgentAck {
    pub action_id: String,
    pub ok: bool,
    pub error: String,
    /// Wallpaper paths captured before applying, per monitor device path.
    #[serde(default)]
    pub previous_paths: BTreeMap<String, String>,
    /// Desktop fit mode (center/tile/stretch/fit/span/fill) that was active
    /// before applying, so "Restore previous wallpaper" restores the layout too.
    #[serde(default)]
    pub previous_fit: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct AgentPoll {
    pub user: String,
    pub session_id: u32,
    #[serde(default)]
    pub monitors: Vec<MonitorInfo>,
    #[serde(default)]
    pub ack: Option<AgentAck>,
    /// Results for additional actions executed in the same agent batch. The
    /// first result travels in `ack` so older services still see it.
    #[serde(default)]
    pub acks: Vec<AgentAck>,
    #[serde(default)]
    pub ping_only: bool,
    /// Seconds since the last user input in the agent's interactive session.
    #[serde(default)]
    pub idle_secs: u64,
    /// True when the agent's desktop session is locked.
    #[serde(default)]
    pub session_locked: bool,
}

/// Minutes before a due schedule during which installing an application
/// update is forbidden (a generation could start while files are replaced).
pub const UPDATE_INSTALL_BLOCK_MINUTES: i64 = 10;
/// How long a prepared update-install lock keeps new jobs/schedules paused
/// while the installer is starting. The service is restarted by the installer,
/// so the lock normally disappears; it expires on its own if the user cancels
/// the UAC prompt or the installer fails to start.
pub const UPDATE_INSTALL_LOCK_SECS: u64 = 300;

/// Result of the service-side guard that decides whether the application may
/// install a downloaded update right now. Enforced by the backend (the GUI
/// only renders the returned reason).
#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct UpdateInstallGuard {
    pub allowed: bool,
    /// Empty when allowed. Otherwise one of:
    /// `generation` (an active/paused job), `queue` (queued jobs),
    /// `schedule` (an enabled schedule is due or runs within 10 minutes),
    /// `schedule_idle` (an enabled idle schedule without a computed next run).
    pub reason: String,
    /// Minutes until the blocking schedule's next run (0 = due now/overdue or
    /// unknown). Only set for `schedule`.
    #[serde(default)]
    pub minutes_until_run: Option<u32>,
    /// Schedule name for schedule blockers; checks are denied with a message
    /// built by the GUI from `reason` + these fields.
    #[serde(default)]
    pub detail: String,
}

impl UpdateInstallGuard {
    pub fn allow() -> Self {
        Self {
            allowed: true,
            ..Self::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sched(mode: &str) -> Schedule {
        Schedule {
            id: "s1".into(),
            name: "test".into(),
            mode: mode.into(),
            enabled: true,
            prompt: "fixed prompt".into(),
            negative_prompt: String::new(),
            params: ScheduleParams {
                time: "09:00".into(),
                ..ScheduleParams::default()
            },
            next_run_at: None,
            last_run_at: None,
            created_at: String::new(),
        }
    }

    #[test]
    fn normalize_legacy_migrates_random_mode_and_prompt_fields() {
        // Legacy custom_prompt wins over categories and becomes the fixed prompt.
        let mut s = sched("random");
        s.prompt.clear();
        s.params.custom_prompt = Some("custom fixed".into());
        s.params.categories = vec!["Space".into(), "custom:other".into()];
        s.normalize_legacy();
        assert_eq!(s.mode, "interval");
        assert_eq!(s.prompt, "custom fixed");
        assert!(s.params.prompt_list.is_empty());
        assert!(s.params.categories.is_empty());
        assert!(s.params.custom_prompt.is_none());

        // custom:<text> categories become prompt_list entries; built-ins drop.
        let mut s = sched("random");
        s.prompt = "   ".into();
        s.params.interval_minutes = 60;
        s.params.categories = vec![
            "Space".into(),
            "custom:  misty valley  ".into(),
            "custom:".into(),
            "custom:golden field".into(),
        ];
        s.normalize_legacy();
        assert_eq!(s.mode, "interval");
        assert!(s.prompt.trim().is_empty());
        assert_eq!(
            s.params.prompt_list,
            vec![
                SchedulePrompt { prompt: "misty valley".into(), negative_prompt: String::new() },
                SchedulePrompt { prompt: "golden field".into(), negative_prompt: String::new() },
            ]
        );
        assert!(s.params.categories.is_empty());

        // Idempotent: second run keeps the migrated list and mode.
        let snapshot = s.params.prompt_list.clone();
        s.normalize_legacy();
        assert_eq!(s.mode, "interval");
        assert_eq!(s.params.prompt_list, snapshot);

        // Existing prompt_list is never overwritten by legacy categories.
        let mut s = sched("random");
        s.prompt.clear();
        s.params.interval_minutes = 60;
        s.params.prompt_list =
            vec![SchedulePrompt { prompt: "keep".into(), negative_prompt: "neg".into() }];
        s.params.categories = vec!["custom:ignored".into()];
        s.normalize_legacy();
        assert_eq!(s.mode, "interval");
        assert_eq!(s.params.prompt_list.len(), 1);
        assert_eq!(s.params.prompt_list[0].prompt, "keep");
        assert!(s.params.categories.is_empty());

        // Non-interval schedules keep their mode and fixed prompt; legacy fields drop.
        let mut s = sched("daily");
        s.params.custom_prompt = Some("legacy".into());
        s.params.categories = vec!["custom:legacy".into()];
        s.normalize_legacy();
        assert_eq!(s.mode, "daily");
        assert_eq!(s.prompt, "fixed prompt");
        assert!(s.params.prompt_list.is_empty());
        assert!(s.params.categories.is_empty());
        assert!(s.params.custom_prompt.is_none());
    }

    #[test]
    fn schedule_prompt_list_roundtrips_without_legacy_keys() {
        let mut s = sched("daily");
        s.params.prompt_list = vec![SchedulePrompt {
            prompt: "forest".into(),
            negative_prompt: "blur".into(),
        }];
        s.params.categories = vec!["Space".into()];
        s.params.custom_prompt = Some("legacy".into());
        let json = serde_json::to_string(&s.params).unwrap();
        assert!(json.contains("prompt_list"));
        assert!(!json.contains("categories"));
        assert!(!json.contains("custom_prompt"));
        let back: ScheduleParams = serde_json::from_str(&json).unwrap();
        assert_eq!(back.prompt_list, s.params.prompt_list);
        assert!(back.categories.is_empty());
        assert!(back.custom_prompt.is_none());
    }

    #[test]
    fn schedule_validation_enforces_prompt_and_prompt_list_rules() {
        // Fixed prompt required for every mode except seasonal.
        let mut s = sched("daily");
        s.prompt.clear();
        assert!(s.validate().unwrap_err().contains("Prompt must not be empty"));
        s.mode = "interval".into();
        s.params.interval_minutes = 30;
        let err = s.validate().unwrap_err();
        assert!(err.contains("Prompt must not be empty"), "{err}");
        s.mode = "seasonal".into();
        assert!(s.validate().is_ok());

        // The removed `random` timing mode is rejected outright.
        let mut removed = sched("random");
        removed.params.interval_minutes = 30;
        assert!(removed.validate().unwrap_err().contains("Unknown schedule mode"));

        // Interval mode with a fixed prompt stays valid (no prompt list needed).
        let mut s = sched("interval");
        s.params.interval_minutes = 30;
        assert!(s.validate().is_ok());

        // Idle mode needs no date/time and uses the idle/resource conditions.
        let mut idle = sched("idle");
        idle.params.time.clear();
        idle.params.date.clear();
        idle.params.require_idle = true;
        idle.params.min_idle_minutes = Some(10);
        idle.params.max_cpu_percent = 25.0;
        idle.params.max_gpu_percent = 30.0;
        idle.params.min_free_ram_mb = 2048;
        assert!(idle.validate().is_ok());
        idle.prompt.clear();
        assert!(idle.validate().unwrap_err().contains("Prompt must not be empty"));
        idle.prompt = "idle prompt".into();
        idle.params.min_idle_minutes = Some(0);
        assert!(idle.validate().is_err());

        // A non-empty list supplies prompts for every mode, even seasonal.
        let mut s = sched("seasonal");
        s.prompt.clear();
        s.params.prompt_list = vec![SchedulePrompt {
            prompt: "entry".into(),
            negative_prompt: "neg".into(),
        }];
        assert!(s.validate().is_ok());

        // Every entry prompt is required; the error names the entry index.
        s.params.prompt_list = vec![
            SchedulePrompt { prompt: "ok".into(), negative_prompt: String::new() },
            SchedulePrompt { prompt: "   ".into(), negative_prompt: String::new() },
        ];
        let err = s.validate().unwrap_err();
        assert!(err.contains("Prompt list entry 2"), "{err}");
        assert!(err.contains("empty"), "{err}");

        // Entry prompt/negative prompt limits (8000 bytes).
        let mut s = sched("daily");
        s.params.prompt_list = vec![SchedulePrompt {
            prompt: "x".repeat(MAX_PROMPT_BYTES + 1),
            negative_prompt: String::new(),
        }];
        assert!(s.validate().unwrap_err().contains("too long"));
        s.params.prompt_list = vec![SchedulePrompt {
            prompt: "x".into(),
            negative_prompt: "y".repeat(MAX_PROMPT_BYTES + 1),
        }];
        assert!(s.validate().unwrap_err().contains("negative prompt is too long"));
        s.params.prompt_list = vec![SchedulePrompt {
            prompt: "x".repeat(MAX_PROMPT_BYTES),
            negative_prompt: "y".repeat(MAX_PROMPT_BYTES),
        }];
        assert!(s.validate().is_ok());
    }

    #[test]
    fn schedule_validation_enforces_gpu_condition_range() {
        let mut s = sched("daily");
        assert_eq!(s.params.max_gpu_percent, 0.0);
        assert!(s.validate().is_ok(), "0 disables the GPU check");

        s.params.max_gpu_percent = 35.5;
        assert!(s.validate().is_ok());

        s.params.max_gpu_percent = 100.0;
        assert!(s.validate().is_ok());

        for bad in [-0.1, 100.1, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            s.params.max_gpu_percent = bad;
            let err = s.validate().unwrap_err();
            assert!(
                err.contains("GPU condition must be between 0 and 100 percent"),
                "unexpected error for {bad}: {err}"
            );
        }

        // Existing CPU validation stays intact and independent.
        s.params.max_gpu_percent = 50.0;
        s.params.max_cpu_percent = 101.0;
        let err = s.validate().unwrap_err();
        assert!(err.contains("CPU condition"), "{err}");
    }

    #[test]
    fn schedule_params_gpu_defaults_and_roundtrips() {
        let legacy: ScheduleParams = serde_json::from_str(r#"{"time":"09:00"}"#).unwrap();
        assert_eq!(legacy.max_gpu_percent, 0.0);
        let mut params = ScheduleParams::default();
        params.max_gpu_percent = 42.0;
        let json = serde_json::to_string(&params).unwrap();
        assert!(json.contains("max_gpu_percent"));
        let back: ScheduleParams = serde_json::from_str(&json).unwrap();
        assert_eq!(back.max_gpu_percent, 42.0);
    }

    #[test]
    fn notify_action_and_agent_poll_accept_legacy_payloads() {
        let legacy = serde_json::from_str::<WallpaperActionKind>(
            r#"{"Notify":{"title":"Wallpaper AI","body":"Image generated"}}"#,
        )
        .unwrap();
        match legacy {
            WallpaperActionKind::Notify {
                title,
                body,
                image_path,
                undo_label,
                apply_label,
                apply_job_id,
            } => {
                assert_eq!(title, "Wallpaper AI");
                assert_eq!(body, "Image generated");
                assert!(image_path.is_none());
                assert!(undo_label.is_none());
                assert!(apply_label.is_none());
                assert!(apply_job_id.is_none());
            }
            other => panic!("unexpected action: {other:?}"),
        }

        let rich = serde_json::from_str::<WallpaperActionKind>(
            r#"{"Notify":{"title":"Обои обновлены","body":"кот","image_path":"C:\\img.png","undo_label":"Отменить применение"}}"#,
        )
        .unwrap();
        match rich {
            WallpaperActionKind::Notify {
                title,
                body,
                image_path,
                undo_label,
                apply_label,
                apply_job_id,
            } => {
                assert_eq!(title, "Обои обновлены");
                assert_eq!(body, "кот");
                assert_eq!(image_path.as_deref(), Some(r"C:\img.png"));
                assert_eq!(undo_label.as_deref(), Some("Отменить применение"));
                assert!(apply_label.is_none());
                assert!(apply_job_id.is_none());
            }
            other => panic!("unexpected action: {other:?}"),
        }

        let apply = serde_json::from_str::<WallpaperActionKind>(
            r#"{"Notify":{"title":"Image generated","body":"кот","image_path":"C:\\img.png","apply_label":"Set wallpaper","apply_job_id":"job-42"}}"#,
        )
        .unwrap();
        match apply {
            WallpaperActionKind::Notify {
                title,
                body,
                image_path,
                undo_label,
                apply_label,
                apply_job_id,
            } => {
                assert_eq!(title, "Image generated");
                assert_eq!(body, "кот");
                assert_eq!(image_path.as_deref(), Some(r"C:\img.png"));
                assert!(undo_label.is_none());
                assert_eq!(apply_label.as_deref(), Some("Set wallpaper"));
                assert_eq!(apply_job_id.as_deref(), Some("job-42"));
            }
            other => panic!("unexpected action: {other:?}"),
        }

        let poll: AgentPoll = serde_json::from_str(r#"{"user":"u","session_id":1}"#).unwrap();
        assert!(poll.ack.is_none());
        assert!(poll.acks.is_empty());
    }

    #[test]
    fn background_predicate_selects_quiet_and_background_jobs_only() {
        let mut p = GenerationParams::default();
        assert!(!p.is_background()); // manual, not quiet
        p.source = "manual".into();
        assert!(!p.is_background());
        p.quiet = true;
        assert!(p.is_background()); // GUI "Quiet mode" checkbox
        p.quiet = false;
        for source in ["tray", "schedule:s1", "schedule", "idle", "lock"] {
            p.source = source.into();
            assert!(p.is_background(), "source {source} must be background");
        }
        p.source = "retry".into();
        assert!(!p.is_background());
        p.quiet = true;
        assert!(p.is_background());
        // An explicit manual run (e.g. schedule "Run now") is never background,
        // even when it inherits schedule/quiet settings and schedule metadata.
        let mut manual = GenerationParams::default();
        manual.manual = true;
        manual.quiet = true;
        manual.source = "schedule:s1".into();
        assert!(!manual.is_background());
    }

    #[test]
    fn status_wait_reasons_are_backward_compatible_and_roundtrip() {
        let mut value = serde_json::to_value(ServiceStatus::default()).unwrap();
        value.as_object_mut().unwrap().remove("schedule_waits");
        let old: ServiceStatus = serde_json::from_value(value.clone()).unwrap();
        assert!(old.schedule_waits.is_empty());
        let wait = ScheduleWaitReason {
            schedule_id: "s1".into(),
            key: "cpu".into(),
            detail: "CPU load 50% is above the 25% limit".into(),
        };
        value["schedule_waits"] = serde_json::to_value(vec![wait.clone()]).unwrap();
        let new: ServiceStatus = serde_json::from_value(value).unwrap();
        assert_eq!(new.schedule_waits, vec![wait]);
    }

    #[test]
    fn job_pause_metadata_defaults_for_older_payloads_and_roundtrips() {
        let job = Job {
            id: "job-1".into(),
            status: JobStatus::Running,
            priority: 0,
            params: GenerationParams::default(),
            created_at: String::new(),
            started_at: None,
            finished_at: None,
            error: None,
            image_path: None,
            history_id: None,
            attempts: 1,
            stage: "paused".into(),
            progress_step: 3,
            progress_total: 20,
            elapsed_ms: 1200,
            worker_pid: None,
            wait_reasons: vec!["user-active".into(), "external-cpu".into()],
            stage_before_pause: "vae_decode".into(),
            resume_override: true,
        };
        let mut value = serde_json::to_value(&job).unwrap();
        {
            let obj = value.as_object_mut().unwrap();
            obj.remove("wait_reasons");
            obj.remove("stage_before_pause");
            obj.remove("resume_override");
        }
        let legacy: Job = serde_json::from_value(value).unwrap();
        assert!(legacy.wait_reasons.is_empty());
        assert!(legacy.stage_before_pause.is_empty());
        assert!(!legacy.resume_override);

        let back: Job = serde_json::from_str(&serde_json::to_string(&job).unwrap()).unwrap();
        assert_eq!(back.wait_reasons, job.wait_reasons);
        assert_eq!(back.stage_before_pause, "vae_decode");
        assert!(back.resume_override);
    }

    #[test]
    fn generation_vae_params_default_serde_and_effective_path() {
        // Legacy params without VAE fields deserialize to safe fallbacks.
        let legacy: GenerationParams = serde_json::from_str(
            r#"{"prompt":"p","width":512,"height":512,"steps":20,"cfg_scale":7.0,"seed":-1}"#,
        )
        .unwrap();
        assert!(legacy.vae_path.is_none());
        assert_eq!(legacy.vae_decode, VaeDecodeMode::Auto);
        assert!(legacy.validate().is_ok());

        // Explicit JSON null is the same as an omitted override.
        let with_null: GenerationParams = serde_json::from_str(
            r#"{"prompt":"p","width":512,"height":512,"steps":20,"cfg_scale":7.0,"seed":-1,"vae_path":null,"vae_decode":"auto"}"#,
        )
        .unwrap();
        assert!(with_null.vae_path.is_none());
        assert_eq!(with_null.effective_vae_path("C:\\vae\\global.safetensors").as_deref(), Some("C:\\vae\\global.safetensors"));

        // None follows the global Settings VAE; empty global -> built-in VAE.
        assert_eq!(legacy.effective_vae_path(""), None);
        assert_eq!(
            legacy.effective_vae_path("  C:\\vae\\global.safetensors  "),
            Some("C:\\vae\\global.safetensors".to_string())
        );

        // Explicit empty/whitespace selects the model's built-in VAE and
        // disables the global fallback; it is never returned as a path.
        let mut builtin = GenerationParams::default();
        builtin.vae_path = Some("   ".into());
        assert_eq!(builtin.effective_vae_path("C:\\vae\\global.safetensors"), None);
        let builtin_json = serde_json::to_string(&builtin).unwrap();
        let builtin_back: GenerationParams = serde_json::from_str(&builtin_json).unwrap();
        assert_eq!(builtin_back.vae_path.as_deref(), Some("   "));
        assert_eq!(builtin_back.effective_vae_path("C:\\vae\\global.safetensors"), None);

        // Per-job custom path wins over the global path and is trimmed.
        let custom = GenerationParams {
            vae_path: Some("  C:\\vae\\custom.ckpt  ".into()),
            vae_decode: VaeDecodeMode::Tiled,
            ..Default::default()
        };
        assert_eq!(
            custom.effective_vae_path("C:\\vae\\global.safetensors"),
            Some("C:\\vae\\custom.ckpt".to_string())
        );
        let json = serde_json::to_string(&custom).unwrap();
        assert!(json.contains("\"vae_decode\":\"tiled\""), "{json}");
        let back: GenerationParams = serde_json::from_str(&json).unwrap();
        assert_eq!(back.vae_path, custom.vae_path);
        assert_eq!(back.vae_decode, VaeDecodeMode::Tiled);

        assert_eq!(VaeDecodeMode::parse("auto"), Some(VaeDecodeMode::Auto));
        assert_eq!(VaeDecodeMode::parse(""), Some(VaeDecodeMode::Auto));
        assert_eq!(VaeDecodeMode::parse("always"), Some(VaeDecodeMode::Tiled));
        assert_eq!(VaeDecodeMode::parse("tiled"), Some(VaeDecodeMode::Tiled));
        assert_eq!(VaeDecodeMode::parse("off"), Some(VaeDecodeMode::Full));
        assert_eq!(VaeDecodeMode::parse("full"), Some(VaeDecodeMode::Full));
        assert_eq!(VaeDecodeMode::parse("bogus"), None);

        // Validation rejects malformed VAE paths.
        let mut bad = GenerationParams::default();
        bad.vae_path = Some("C:\\vae\\bad\0.safetensors".into());
        assert!(bad.validate().unwrap_err().contains("NUL"));
        bad.vae_path = Some("x".repeat(4097));
        assert!(bad.validate().unwrap_err().contains("too long"));
    }

    #[test]
    fn schedule_vae_params_serde_defaults_and_roundtrip() {
        let legacy: ScheduleParams = serde_json::from_str(r#"{"time":"09:00"}"#).unwrap();
        assert!(legacy.vae_path.is_none());
        assert_eq!(legacy.vae_decode, VaeDecodeMode::Auto);

        let params = ScheduleParams {
            time: "09:00".into(),
            vae_path: Some("C:\\vae\\custom.safetensors".into()),
            vae_decode: VaeDecodeMode::Full,
            ..Default::default()
        };
        let json = serde_json::to_string(&params).unwrap();
        assert!(json.contains("\"vae_decode\":\"full\""), "{json}");
        let back: ScheduleParams = serde_json::from_str(&json).unwrap();
        assert_eq!(back.vae_path, params.vae_path);
        assert_eq!(back.vae_decode, VaeDecodeMode::Full);

        let mut bad = Schedule {
            id: "s".into(),
            name: "n".into(),
            mode: "daily".into(),
            enabled: true,
            prompt: "p".into(),
            negative_prompt: String::new(),
            params,
            next_run_at: None,
            last_run_at: None,
            created_at: String::new(),
        };
        bad.params.vae_path = Some("bad\0path".into());
        assert!(bad.validate().unwrap_err().contains("NUL"));
    }
}
