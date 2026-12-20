#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Wallpaper AI — Slint desktop GUI.
//!
//! The GUI is only a client: it talks to `WallpaperAIService` over the local
//! named pipe and never starts inference itself. All long-running work happens
//! in the service / inference worker, so closing or crashing this window does
//! not interrupt generation or scheduled jobs.
//!
//! Threading model: the Slint event loop runs on the main thread. A tokio
//! runtime hosts one backend task that owns the IPC conversation with the
//! service, polls status/progress periodically and pushes state to the UI via
//! `slint::invoke_from_event_loop`. UI callbacks only send messages into that
//! task through an unbounded channel.

slint::include_modules!();

use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::c_void;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::{Duration, Instant};

use slint::{
    ComponentHandle, Image, Model, ModelRc, SharedPixelBuffer, SharedString, VecModel, Weak,
};
use tokio::sync::mpsc;
use wallpaper_core::settings::RANDOM_CATEGORIES;
use wallpaper_core::*;
use wallpaper_ipc::{Request, Response};
use windows::core::w;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, ERROR_SUCCESS, WAIT_OBJECT_0};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForMultipleObjects, EVENT_MODIFY_STATE,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const COLOR_OK: (u8, u8, u8) = (74, 222, 128);
const COLOR_WARN: (u8, u8, u8) = (251, 191, 36);
const COLOR_ERR: (u8, u8, u8) = (255, 107, 107);
const COLOR_ACCENT: (u8, u8, u8) = (139, 124, 255);

// ===========================================================================
// Messages: UI -> backend
// ===========================================================================

#[derive(Clone)]
struct GenerateForm {
    prompt: String,
    negative_prompt: String,
    width: String,
    height: String,
    steps: String,
    cfg: String,
    seed: String,
    sampler: String,
    backend: String,
    quiet: bool,
    fit_desktop: bool,
    allow_upscale: bool,
    /// Attached LoRA adapters: (library id, weight text).
    loras: Vec<(String, String)>,
}

#[derive(Clone)]
struct SettingsForm {
    theme: String,
    prompt: String,
    negative: String,
    width: String,
    height: String,
    steps: String,
    cfg: String,
    seed: String,
    backend: String,
    device: String,
    threads: String,
    cpu_cores: String,
    vae: String,
    sampler: String,
    scheduler: String,
    fit: String,
    monitor: String,
    rotation_enabled: bool,
    rotation_interval: String,
    apply_manual: bool,
    apply_scheduled: bool,
    quiet_mode: bool,
    quiet_threads: String,
    quiet_low_prio: bool,
    quiet_mem: String,
    quiet_gpu: String,
    away_minutes: String,
    idle_enabled: bool,
    idle_cpu: String,
    idle_minutes: String,
    idle_ram: String,
    pause_battery: bool,
    notifications: bool,
    close_tray: bool,
    low_priority: bool,
    hemisphere: String,
    season_override: String,
    categories: Vec<String>,
    auto_fit_desktop: bool,
    upscale_to_desktop: bool,
    lock_generation_enabled: bool,
    /// Attached LoRA adapters: (library id, weight text).
    default_loras: Vec<(String, String)>,
}

#[derive(Clone)]
struct ScheduleForm {
    id: String,
    name: String,
    mode: String,
    prompt: String,
    negative: String,
    time: String,
    date: String,
    interval: String,
    season: String,
    width: String,
    height: String,
    steps: String,
    weekdays: Vec<u32>,
    quiet: bool,
    apply: bool,
    enabled: bool,
    backend: String,
    model: String,
    lora_default: bool,
    /// Attached LoRA adapters when `lora_default` is false: (id, weight text).
    loras: Vec<(String, String)>,
    require_idle: bool,
    min_idle: String,
    require_locked: bool,
    max_cpu: String,
    min_ram: String,
}

enum FolderKind {
    Images,
    Models,
    Loras,
}

/// Raw RGBA pixels. Kept as plain data so it can cross threads; converted to a
/// `slint::Image` on the UI thread (Slint images/models are not `Send`).
#[derive(Clone)]
struct RawImage {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl RawImage {
    fn into_slint(self) -> Image {
        let width = self.width.max(1);
        let height = self.height.max(1);
        let buffer = SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&self.rgba, width, height);
        Image::from_rgba8(buffer)
    }
}

enum Msg {
    // UI callbacks
    Generate(GenerateForm),
    CancelActive,
    RetryJob(String),
    RemoveJob(String),
    ApplyPreview,
    ApplyHistory(String),
    CopyPrompt(String),
    SaveImage,
    CopyImage,
    ViewDetails(String),
    OpenFolder(FolderKind),
    SelectHistory(String),
    DeleteHistory(String),
    SearchHistory(String),
    NewSchedule,
    EditSchedule(String),
    SaveSchedule(ScheduleForm),
    RunSchedule(String),
    DeleteSchedule(String),
    ToggleCategory(String),
    TogglePause,
    ImportModel(String),
    SetDefaultModel(String),
    ProbeModel(String),
    RemoveModel(String),
    SaveSettings(SettingsForm),
    ReloadSettings,
    RefreshAll,
    RestartWorker,
    RestoreWallpaper,
    ToggleGenLora(String),
    SetGenLoraWeight(String, String),
    ToggleSchLora(String),
    SetSchLoraWeight(String, String),
    ToggleLora(String),
    SetLoraWeight(String, String),
    ImportLora(String),
    RemoveLora(String),

    // Internal completions of background tasks
    ImportFinished { ok: bool, message: String },
    ProbeFinished { ok: bool, message: String },
    LoraOpFinished { ok: bool, message: String },
    PreviewReady {
        path: String,
        title: String,
        meta: String,
        prompt: String,
        image: RawImage,
        announce: bool,
        navigate: bool,
    },
    ThumbsReady(Vec<(String, RawImage)>),
}

/// Plain (Send) snapshot of a history row; converted to `HistoryRow` on the UI
/// thread because `slint::Image` is not `Send`.
struct HistPlain {
    id: String,
    prompt: String,
    meta: String,
    path: String,
    status: String,
    thumb: Option<RawImage>,
}

// ===========================================================================
// Small formatting helpers
// ===========================================================================

fn rgb(c: (u8, u8, u8)) -> slint::Color {
    slint::Color::from_rgb_u8(c.0, c.1, c.2)
}

// ===========================================================================
// Theme: Windows 11 Fluent palettes (light / dark), following the Windows
// "app mode" and accent color in System mode.
// ===========================================================================

type Rgb = (u8, u8, u8);

struct Palette {
    bg: Rgb,
    sidebar: Rgb,
    panel: Rgb,
    panel2: Rgb,
    hover: Rgb,
    pressed: Rgb,
    nav_selected: Rgb,
    input: Rgb,
    input_disabled: Rgb,
    border: Rgb,
    border_strong: Rgb,
    text: Rgb,
    muted: Rgb,
    faint: Rgb,
    disabled_text: Rgb,
    accent: Rgb,
    accent_dark: Rgb,
    accent_soft: Rgb,
    on_accent: Rgb,
    danger: Rgb,
    ok: Rgb,
    warn: Rgb,
}

fn palette_light() -> Palette {
    Palette {
        bg: (0xF3, 0xF3, 0xF3),
        sidebar: (0xF0, 0xF0, 0xF0),
        panel: (0xFF, 0xFF, 0xFF),
        panel2: (0xF7, 0xF7, 0xF7),
        hover: (0xE9, 0xE9, 0xE9),
        pressed: (0xDE, 0xDE, 0xDE),
        nav_selected: (0xE2, 0xE2, 0xE2),
        input: (0xFF, 0xFF, 0xFF),
        input_disabled: (0xEF, 0xEF, 0xEF),
        border: (0xE5, 0xE5, 0xE5),
        border_strong: (0xC8, 0xC8, 0xC8),
        text: (0x1B, 0x1B, 0x1B),
        muted: (0x5D, 0x5D, 0x5D),
        faint: (0x8A, 0x8A, 0x8A),
        disabled_text: (0xA6, 0xA6, 0xA6),
        accent: (0x00, 0x67, 0xC0),
        accent_dark: (0x00, 0x5A, 0x9E),
        accent_soft: (0xE1, 0xEE, 0xF8),
        on_accent: (0xFF, 0xFF, 0xFF),
        danger: (0xC4, 0x2B, 0x1C),
        ok: (0x0F, 0x7B, 0x0F),
        warn: (0x9D, 0x5D, 0x00),
    }
}

fn palette_dark() -> Palette {
    Palette {
        bg: (0x20, 0x20, 0x20),
        sidebar: (0x1C, 0x1C, 0x1C),
        panel: (0x2B, 0x2B, 0x2B),
        panel2: (0x32, 0x32, 0x32),
        hover: (0x38, 0x38, 0x38),
        pressed: (0x42, 0x42, 0x42),
        nav_selected: (0x2D, 0x2D, 0x2D),
        input: (0x2D, 0x2D, 0x2D),
        input_disabled: (0x26, 0x26, 0x26),
        border: (0x3A, 0x3A, 0x3A),
        border_strong: (0x4D, 0x4D, 0x4D),
        text: (0xFF, 0xFF, 0xFF),
        muted: (0xC7, 0xC7, 0xC7),
        faint: (0x8F, 0x8F, 0x8F),
        disabled_text: (0x6E, 0x6E, 0x6E),
        accent: (0x60, 0xCD, 0xFF),
        accent_dark: (0x7A, 0xD8, 0xFF),
        accent_soft: (0x1E, 0x3A, 0x4A),
        on_accent: (0x00, 0x00, 0x00),
        danger: (0xFF, 0x6B, 0x6B),
        ok: (0x6C, 0xCB, 0x5F),
        warn: (0xFC, 0xE1, 0x00),
    }
}

fn luminance(c: Rgb) -> f32 {
    (0.299 * c.0 as f32 + 0.587 * c.1 as f32 + 0.114 * c.2 as f32) / 255.0
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round().clamp(0.0, 255.0) as u8;
    (f(a.0, b.0), f(a.1, b.1), f(a.2, b.2))
}

fn apply_accent(p: &mut Palette, accent: Rgb, dark: bool) {
    if dark {
        // Windows 11 lightens the user accent on dark surfaces for contrast.
        let base = if luminance(accent) < 0.55 { mix(accent, (255, 255, 255), 0.42) } else { accent };
        p.accent = base;
        p.accent_dark = mix(base, (255, 255, 255), 0.16);
        p.accent_soft = mix(p.bg, base, 0.28);
        p.on_accent = if luminance(base) > 0.55 { (0, 0, 0) } else { (255, 255, 255) };
    } else {
        p.accent = accent;
        p.accent_dark = mix(accent, (0, 0, 0), 0.16);
        p.accent_soft = mix((255, 255, 255), accent, 0.14);
        p.on_accent = if luminance(accent) > 0.62 { (0, 0, 0) } else { (255, 255, 255) };
    }
}

fn reg_dword(subkey: &str, value: &str) -> Option<u32> {
    let sub: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
    let val: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    let mut data: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            windows::core::PCWSTR(sub.as_ptr()),
            windows::core::PCWSTR(val.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut data as *mut u32 as *mut c_void),
            Some(&mut size),
        )
    };
    (status == ERROR_SUCCESS).then_some(data)
}

/// Windows "app mode": true when Settings → Personalization → Colors uses Dark.
fn windows_apps_dark() -> bool {
    reg_dword(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
        "AppsUseLightTheme",
    )
    .map(|v| v == 0)
    .unwrap_or(false)
}

/// User accent color from DWM (stored as 0xAABBGGRR).
fn windows_accent_color() -> Option<Rgb> {
    let v = reg_dword("Software\\Microsoft\\Windows\\DWM", "AccentColor")?;
    let r = (v & 0xFF) as u8;
    let g = ((v >> 8) & 0xFF) as u8;
    let b = ((v >> 16) & 0xFF) as u8;
    if (v >> 24) == 0 && r == 0 && g == 0 && b == 0 {
        None
    } else {
        Some((r, g, b))
    }
}

fn resolve_dark(theme: &str) -> bool {
    match theme {
        "dark" => true,
        "light" => false,
        _ => windows_apps_dark(),
    }
}

fn apply_theme(ui: &AppWindow, dark: bool, accent: Option<Rgb>) {
    let mut p = if dark { palette_dark() } else { palette_light() };
    if let Some(a) = accent {
        apply_accent(&mut p, a, dark);
    }
    let c = ui.global::<AppColors>();
    c.set_bg(rgb(p.bg));
    c.set_sidebar(rgb(p.sidebar));
    c.set_panel(rgb(p.panel));
    c.set_panel2(rgb(p.panel2));
    c.set_hover(rgb(p.hover));
    c.set_pressed(rgb(p.pressed));
    c.set_nav_selected(rgb(p.nav_selected));
    c.set_input(rgb(p.input));
    c.set_input_disabled(rgb(p.input_disabled));
    c.set_border(rgb(p.border));
    c.set_border_strong(rgb(p.border_strong));
    c.set_text(rgb(p.text));
    c.set_muted(rgb(p.muted));
    c.set_faint(rgb(p.faint));
    c.set_disabled_text(rgb(p.disabled_text));
    c.set_accent(rgb(p.accent));
    c.set_accent_dark(rgb(p.accent_dark));
    c.set_accent_soft(rgb(p.accent_soft));
    c.set_on_accent(rgb(p.on_accent));
    c.set_danger(rgb(p.danger));
    c.set_danger_soft(rgb(if dark { (0x3A, 0x24, 0x22) } else { (0xFD, 0xEC, 0xEA) }));
    c.set_ok(rgb(p.ok));
    c.set_warn(rgb(p.warn));
}

fn fmt_ms(ms: u64) -> String {
    let s = ms / 1000;
    if s < 60 {
        format!("{s}s")
    } else {
        let m = s / 60;
        let r = s % 60;
        if m < 60 {
            format!("{m}m {r:02}s")
        } else {
            format!("{}h {:02}m {:02}s", m / 60, m % 60, r)
        }
    }
}

fn fmt_uptime(secs: u64) -> String {
    format!("{:02}:{:02}:{:02}", secs / 3600, (secs % 3600) / 60, secs % 60)
}

fn fmt_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * KB;
    const GB: f64 = 1024.0 * MB;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.0} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

/// One-line bottom-strip summary of the backend's own resource usage.
fn format_app_metrics(m: &AppMetrics) -> String {
    let procs = match m.worker_pid {
        Some(w) if w != m.service_pid => format!("svc #{} + worker #{}", m.service_pid, w),
        _ => format!("svc #{} (worker idle)", m.service_pid),
    };
    let disk = if m.disk_used_mb >= 1024 {
        format!("{:.2} GB", m.disk_used_mb as f64 / 1024.0)
    } else {
        format!("{} MB", m.disk_used_mb)
    };
    let gpu = match m.gpu_percent {
        Some(v) => format!("{v:.1}%"),
        None => "n/a".to_string(),
    };
    let backend = if m.backend.is_empty() {
        String::new()
    } else {
        format!(" [{}]", m.backend)
    };
    format!(
        "{procs}  ·  CPU {:.1}%  ·  RAM {} MB (priv {})  ·  Disk {disk}, I/O {:.0}/R {:.0}/W KB/s  ·  GPU {gpu}{backend}",
        m.cpu_percent, m.ram_used_mb, m.ram_private_mb, m.disk_read_kbps, m.disk_write_kbps
    )
}

fn truncate(s: &str, max: usize) -> String {
    let cleaned: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if cleaned.chars().count() > max {
        let mut t: String = cleaned.chars().take(max).collect();
        t.push('…');
        t
    } else {
        cleaned
    }
}

fn local_time(rfc3339: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(rfc3339)
        .map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_else(|_| rfc3339.to_string())
}

fn history_meta(r: &HistoryRecord) -> String {
    format!(
        "{}×{} • {} steps • seed {} • CFG {:.1} • {} • {} • {}",
        r.width,
        r.height,
        r.steps,
        r.seed,
        r.cfg_scale,
        if r.backend.is_empty() { "?" } else { &r.backend },
        fmt_ms(r.duration_ms),
        local_time(&r.created_at)
    )
}

fn progress_frac(j: &Job) -> f32 {
    if j.progress_total > 0 {
        (j.progress_step as f32 / j.progress_total as f32).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn job_detail(j: &Job) -> String {
    match j.status {
        JobStatus::Running => match j.stage.as_str() {
            "loading" => format!("Loading model… {}", fmt_ms(j.elapsed_ms)),
            "starting" => "Starting inference worker…".to_string(),
            _ => {
                if j.progress_total > 0 {
                    let pct = (progress_frac(j) * 100.0).round() as u32;
                    let mut s = format!(
                        "Sampling {}/{} steps • {}% • {} elapsed",
                        j.progress_step,
                        j.progress_total,
                        pct,
                        fmt_ms(j.elapsed_ms)
                    );
                    // Linear estimate, only once at least one step has completed.
                    if j.progress_step > 0 && j.progress_step < j.progress_total {
                        let per_step = j.elapsed_ms / j.progress_step as u64;
                        let eta = per_step.saturating_mul((j.progress_total - j.progress_step) as u64);
                        s.push_str(&format!(" • ETA ~{}", fmt_ms(eta)));
                    }
                    s
                } else {
                    format!("Sampling… {} elapsed", fmt_ms(j.elapsed_ms))
                }
            }
        },
        JobStatus::Queued => format!("Queued • {}×{} • {} steps", j.params.width, j.params.height, j.params.steps),
        JobStatus::Completed => format!(
            "{}×{} • {} steps • {}",
            j.params.width,
            j.params.height,
            j.params.steps,
            fmt_ms(j.elapsed_ms)
        ),
        JobStatus::Failed => truncate(j.error.as_deref().unwrap_or("Generation failed"), 120),
        JobStatus::Cancelled => "Cancelled".to_string(),
        JobStatus::Interrupted => truncate(j.error.as_deref().unwrap_or("Interrupted"), 120),
    }
}

fn decode_raw(path: &str, max_side: Option<u32>) -> Option<RawImage> {
    let img = image::open(path).ok()?;
    let rgba = img.to_rgba8();
    let (w, h) = (rgba.width(), rgba.height());
    if w == 0 || h == 0 {
        return None;
    }
    if let Some(m) = max_side {
        if w > m || h > m {
            let scale = m as f32 / w.max(h) as f32;
            let tw = ((w as f32 * scale).round() as u32).max(1);
            let th = ((h as f32 * scale).round() as u32).max(1);
            let thumb = image::imageops::thumbnail(&rgba, tw, th);
            return Some(RawImage {
                width: thumb.width(),
                height: thumb.height(),
                rgba: thumb.into_raw(),
            });
        }
    }
    Some(RawImage {
        width: w,
        height: h,
        rgba: rgba.into_raw(),
    })
}

fn ui_call(ui: &Weak<AppWindow>, f: impl FnOnce(&AppWindow) + Send + 'static) {
    let ui = ui.clone();
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(ui) = ui.upgrade() {
            f(&ui);
        }
    });
}

fn clean_err(e: wallpaper_ipc::IpcError) -> String {
    match e {
        wallpaper_ipc::IpcError::Service(m) => {
            // Service errors arrive as "[code] message"; strip the code prefix.
            if let Some(rest) = m.strip_prefix('[') {
                if let Some(pos) = rest.find("] ") {
                    return rest[pos + 2..].to_string();
                }
            }
            m
        }
        wallpaper_ipc::IpcError::Unavailable(_) | wallpaper_ipc::IpcError::Io(_) => {
            "The Wallpaper AI background service is not reachable".to_string()
        }
        wallpaper_ipc::IpcError::Timeout => "The service did not respond in time".to_string(),
        other => other.to_string(),
    }
}

async fn svc(req: Request) -> Result<Response, String> {
    svc_timeout(req, Duration::from_secs(25)).await
}

async fn svc_timeout(req: Request, timeout: Duration) -> Result<Response, String> {
    wallpaper_ipc::request_timeout(&req, timeout).await.map_err(clean_err)
}

fn parse_u32(v: &str, name: &str) -> Result<u32, String> {
    v.trim()
        .parse::<u32>()
        .map_err(|_| format!("{name} must be a whole number (got '{}')", v.trim()))
}

fn parse_opt_u32(v: &str, name: &str) -> Result<Option<u32>, String> {
    let t = v.trim();
    if t.is_empty() {
        Ok(None)
    } else {
        t.parse::<u32>()
            .map(Some)
            .map_err(|_| format!("{name} must be a whole number (got '{t}')"))
    }
}

fn parse_f32(v: &str, name: &str) -> Result<f32, String> {
    let t = v.trim().replace(',', ".");
    t.parse::<f32>()
        .map_err(|_| format!("{name} must be a number (got '{t}')"))
}

fn parse_i64(v: &str, name: &str) -> Result<i64, String> {
    v.trim()
        .parse::<i64>()
        .map_err(|_| format!("{name} must be a whole number (got '{}')", v.trim()))
}

fn parse_u64(v: &str, name: &str) -> Result<u64, String> {
    v.trim()
        .parse::<u64>()
        .map_err(|_| format!("{name} must be a whole number (got '{}')", v.trim()))
}

// ===========================================================================
// LoRA selections and desktop-size helpers
// ===========================================================================

fn fmt_weight(w: f32) -> String {
    format!("{:.2}", w)
}

fn lora_sel_from_refs(refs: &[LoraRef]) -> Vec<(String, String)> {
    refs.iter()
        .filter(|r| !r.lora_id.trim().is_empty())
        .map(|r| (r.lora_id.clone(), fmt_weight(r.weight)))
        .collect()
}

fn toggle_lora_sel(sel: &mut Vec<(String, String)>, id: &str) {
    if let Some(pos) = sel.iter().position(|(i, _)| i == id) {
        sel.remove(pos);
    } else if sel.len() < 16 {
        sel.push((id.to_string(), fmt_weight(1.0)));
    }
}

fn set_lora_sel_weight(sel: &mut [(String, String)], id: &str, weight: &str) {
    if let Some((_, w)) = sel.iter_mut().find(|(i, _)| i == id) {
        *w = weight.to_string();
    }
}

fn lora_rows(library: &[LoraRecord], selected: &[(String, String)]) -> Vec<LoraRow> {
    library
        .iter()
        .map(|r| {
            let sel = selected.iter().find(|(id, _)| *id == r.id);
            LoraRow {
                id: r.id.clone().into(),
                name: r.name.clone().into(),
                weight: sel.map(|(_, w)| w.clone()).unwrap_or_else(|| fmt_weight(1.0)).into(),
                active: sel.is_some(),
                status: if r.status.is_empty() { "unverified".into() } else { r.status.clone() }.into(),
                size: fmt_size(r.size_bytes).into(),
            }
        })
        .collect()
}

fn collect_lora_rows(rows: &ModelRc<LoraRow>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for i in 0..rows.row_count() {
        if let Some(r) = rows.row_data(i) {
            if r.active {
                out.push((r.id.to_string(), r.weight.to_string()));
            }
        }
    }
    out
}

fn primary_desktop_dims(monitors: &[MonitorInfo]) -> Option<(u32, u32)> {
    monitors
        .iter()
        .find(|m| m.primary && m.width >= 64 && m.height >= 64)
        .or_else(|| monitors.iter().find(|m| m.width >= 64 && m.height >= 64))
        .map(|m| (m.width as u32, m.height as u32))
}

fn round_to_8(v: u32) -> u32 {
    ((((v as f32) / 8.0).round() as u32) * 8).clamp(64, 16384)
}

/// Desktop resolution rounded to the multiple-of-8 generation grid.
fn desktop_gen_dims(monitors: &[MonitorInfo]) -> Option<(u32, u32)> {
    primary_desktop_dims(monitors).map(|(w, h)| (round_to_8(w), round_to_8(h)))
}

/// Default Generate page size: desktop-matched when the saved settings are
/// still at the untouched 512x512 defaults, otherwise the saved size.
fn gen_default_dims(s: &Settings, desktop: Option<(u32, u32)>) -> (String, String) {
    if s.width == 512 && s.height == 512 {
        if let Some((w, h)) = desktop {
            return (w.to_string(), h.to_string());
        }
    }
    (s.width.to_string(), s.height.to_string())
}

// ===========================================================================
// Building service requests from UI forms
// ===========================================================================

fn build_generation_params(f: &GenerateForm, settings: &Settings) -> Result<GenerationParams, String> {
    let prompt = f.prompt.trim().to_string();
    if prompt.is_empty() {
        return Err("Enter a prompt first: describe the wallpaper you want to generate".into());
    }
    let width = parse_u32(&f.width, "Width")?;
    let height = parse_u32(&f.height, "Height")?;
    let steps = parse_u32(&f.steps, "Steps")?;
    let cfg_scale = parse_f32(&f.cfg, "CFG scale")?;
    let seed = if f.seed.trim().is_empty() { -1 } else { parse_i64(&f.seed, "Seed")? };
    let mut loras = Vec::new();
    for (id, w) in &f.loras {
        let weight = if w.trim().is_empty() { 1.0 } else { parse_f32(w, "LoRA weight")? };
        let l = LoraRef::new(id.clone(), weight);
        l.validate()?;
        loras.push(l);
    }
    let params = GenerationParams {
        prompt,
        negative_prompt: f.negative_prompt.trim().to_string(),
        model_id: String::new(),
        width,
        height,
        steps,
        cfg_scale,
        seed,
        sampler: if f.sampler.trim().is_empty() { "auto".into() } else { f.sampler.clone() },
        scheduler: settings.scheduler.clone(),
        backend: if f.backend.trim().is_empty() { None } else { Some(f.backend.clone()) },
        device: None,
        quiet: f.quiet,
        auto_apply: settings.apply_after_manual,
        source: "manual".into(),
        schedule_id: None,
        loras,
        fit_to_desktop: f.fit_desktop,
        allow_upscale: f.allow_upscale,
        target_width: 0,
        target_height: 0,
    };
    params.validate()?;
    Ok(params)
}

fn merge_settings_form(base: &Settings, f: &SettingsForm, has_models: bool) -> Result<Settings, String> {
    let mut s = base.clone();
    s.prompt = f.prompt.clone();
    s.negative_prompt = f.negative.clone();
    s.width = parse_u32(&f.width, "Width")?;
    s.height = parse_u32(&f.height, "Height")?;
    s.steps = parse_u32(&f.steps, "Steps")?;
    s.cfg_scale = parse_f32(&f.cfg, "CFG scale")?;
    s.seed = if f.seed.trim().is_empty() { -1 } else { parse_i64(&f.seed, "Seed")? };
    s.backend = f.backend.clone();
    s.device = f.device.trim().to_string();
    s.cpu_threads = if f.threads.trim().is_empty() { 0 } else { parse_u32(&f.threads, "CPU threads")? };
    s.cpu_cores = f.cpu_cores.trim().to_string();
    if let Err(e) = wallpaper_core::settings::parse_core_mask(&s.cpu_cores) {
        return Err(e);
    }
    s.vae_path = f.vae.trim().to_string();
    s.sampler = f.sampler.clone();
    s.scheduler = f.scheduler.clone();
    s.wallpaper_fit = f.fit.clone();
    s.wallpaper_monitor = f.monitor.clone();
    s.rotation_enabled = f.rotation_enabled;
    s.rotation_interval_minutes = parse_u32(&f.rotation_interval, "Rotation interval")?.max(1);
    s.apply_after_manual = f.apply_manual;
    s.apply_after_scheduled = f.apply_scheduled;
    s.quiet_mode = f.quiet_mode;
    s.quiet_threads = parse_u32(&f.quiet_threads, "Quiet threads")?;
    s.quiet_low_priority = f.quiet_low_prio;
    s.quiet_memory_limit_mb = parse_u32(&f.quiet_mem, "Quiet memory budget")?;
    s.quiet_gpu_limit_mb = if f.quiet_gpu.trim().is_empty() { 0 } else { parse_u32(&f.quiet_gpu, "Quiet GPU cap")? };
    s.away_minutes = parse_u32(&f.away_minutes, "Away after minutes")?;
    s.idle_generation_enabled = f.idle_enabled;
    s.idle_cpu_below = parse_f32(&f.idle_cpu, "Idle CPU threshold")?;
    s.idle_minutes = parse_u32(&f.idle_minutes, "Idle minutes")?;
    s.idle_min_free_ram_mb = parse_u64(&f.idle_ram, "Idle free RAM")?;
    s.pause_on_battery = f.pause_battery;
    s.notifications_enabled = f.notifications;
    s.close_to_tray = f.close_tray;
    s.theme = f.theme.clone();
    s.low_priority = f.low_priority;
    s.hemisphere = f.hemisphere.clone();
    s.season_override = f.season_override.clone();
    if !f.categories.is_empty() {
        s.random_categories = f.categories.clone();
    }
    s.auto_fit_desktop = f.auto_fit_desktop;
    s.upscale_to_desktop = f.upscale_to_desktop;
    s.lock_generation_enabled = f.lock_generation_enabled;
    let mut default_loras = Vec::new();
    for (id, w) in &f.default_loras {
        let weight = if w.trim().is_empty() { 1.0 } else { parse_f32(w, "LoRA weight")? };
        let l = LoraRef::new(id.clone(), weight);
        l.validate()?;
        default_loras.push(l);
    }
    s.default_loras = default_loras;
    if has_models {
        s.first_run_done = true;
    }
    s.sanitize();
    Ok(s)
}

// ===========================================================================
// Backend task
// ===========================================================================

struct Backend {
    ui: Weak<AppWindow>,
    tx: mpsc::UnboundedSender<Msg>,
    close_to_tray: std::sync::Arc<std::sync::atomic::AtomicBool>,

    connected: bool,
    loaded: bool,
    seen_first_status: bool,

    settings: Settings,
    models: Vec<ModelRecord>,
    models_dir: String,
    loras: Vec<LoraRecord>,
    loras_dir: String,
    /// Settings page LoRA selection (attached ids + raw weight text).
    default_loras_sel: Vec<(String, String)>,
    /// Generate page LoRA selection for the next manual generation.
    gen_loras: Vec<(String, String)>,
    /// Schedule form LoRA selection.
    sch_loras: Vec<(String, String)>,
    devices: Vec<DeviceInfo>,
    monitors: Vec<MonitorInfo>,
    schedules: Vec<Schedule>,
    scheduler_paused: bool,
    history: Vec<HistoryRecord>,
    history_query: String,
    thumb_cache: HashMap<String, RawImage>,

    selected_categories: BTreeSet<String>,
    active_job_id: Option<String>,
    last_completed_seen: Option<String>,
    last_jobs_sig: String,
    last_hist_sig: String,

    preview_path: String,
    tick_count: u64,
    last_service_try: Option<Instant>,
    last_agent_try: Option<Instant>,
    agent_missing_warned: bool,
    toast_until: Option<Instant>,
    edit_schedule_id: String,
    theme_key: String,
}

impl Backend {
    fn new(
        ui: Weak<AppWindow>,
        tx: mpsc::UnboundedSender<Msg>,
        close_to_tray: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> Self {
        Self {
            ui,
            tx,
            close_to_tray,
            connected: false,
            loaded: false,
            seen_first_status: false,
            settings: Settings::default(),
            models: Vec::new(),
            models_dir: String::new(),
            loras: Vec::new(),
            loras_dir: String::new(),
            default_loras_sel: Vec::new(),
            gen_loras: Vec::new(),
            sch_loras: Vec::new(),
            devices: Vec::new(),
            monitors: Vec::new(),
            schedules: Vec::new(),
            scheduler_paused: false,
            history: Vec::new(),
            history_query: String::new(),
            thumb_cache: HashMap::new(),
            selected_categories: Settings::default().random_categories.into_iter().collect(),
            active_job_id: None,
            last_completed_seen: None,
            last_jobs_sig: String::new(),
            last_hist_sig: String::new(),
            preview_path: String::new(),
            tick_count: 0,
            last_service_try: None,
            last_agent_try: None,
            agent_missing_warned: false,
            toast_until: None,
            edit_schedule_id: String::new(),
            theme_key: String::new(),
        }
    }

    /// Apply the effective theme (system / light / dark) when it changes.
    fn sync_theme(&mut self) {
        let dark = resolve_dark(&self.settings.theme);
        let accent = windows_accent_color();
        let key = format!("{dark}:{accent:?}");
        if key == self.theme_key {
            return;
        }
        self.theme_key = key;
        let ui = self.ui.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = ui.upgrade() {
                apply_theme(&ui, dark, accent);
            }
        });
    }

    fn toast(&mut self, msg: impl Into<String>) {
        let msg: String = msg.into();
        if msg.trim().is_empty() {
            return;
        }
        self.toast_until = Some(Instant::now() + Duration::from_secs(6));
        let m = SharedString::from(msg);
        ui_call(&self.ui, move |ui| ui.set_toast(m));
    }

    // ------------------------------------------------------------------ tick

    async fn on_tick(&mut self) {
        self.sync_theme();
        // Clear toast once it expires.
        if let Some(until) = self.toast_until {
            if Instant::now() >= until {
                self.toast_until = None;
                ui_call(&self.ui, |ui| ui.set_toast(SharedString::default()));
            }
        }

        match svc(Request::GetStatus).await {
            Ok(Response::Status { status }) => {
                if !self.connected {
                    self.connected = true;
                    self.toast("Connected to the Wallpaper AI service");
                }
                self.apply_status(status).await;
            }
            Ok(_) => {
                self.handle_offline().await;
                return;
            }
            Err(_) => {
                self.handle_offline().await;
                return;
            }
        }

        if !self.loaded {
            self.loaded = true;
            self.initial_load().await;
        }

        self.tick_count = self.tick_count.wrapping_add(1);
        self.refresh_jobs().await;
        self.fetch_metrics().await;
        self.fetch_app_metrics().await;
        if self.tick_count % 3 == 0 {
            self.fetch_logs().await;
        }
        if self.tick_count % 5 == 0 {
            self.fetch_monitors().await;
            self.fetch_schedules().await;
        }
        if self.tick_count % 20 == 0 {
            // Periodically re-scan the model and LoRA library folders in case
            // files were added or removed outside the app.
            self.fetch_models().await;
            self.fetch_loras().await;
        }
    }

    async fn handle_offline(&mut self) {
        if self.connected {
            self.toast("Connection to the service was lost — trying to reconnect…");
        }
        self.connected = false;
        self.loaded = false;
        self.last_jobs_sig.clear();
        let info = "Service status: OFFLINE\n\nThe Wallpaper AI background service (WallpaperAIService) is not reachable over the local control pipe. The GUI keeps trying to reconnect automatically. If the service is not installed or stopped, start it from Services (services.msc) or run \"WallpaperAIService.exe --console\" for diagnostics.";
        ui_call(&self.ui, move |ui| {
            ui.set_service_available(false);
            ui.set_status_color(rgb(COLOR_ERR));
            ui.set_status_text("Service: unavailable".into());
            ui.set_has_active_job(false);
            ui.set_busy(false);
            ui.set_status_info(info.into());
            ui.set_app_monitor_text("backend offline — CPU/RAM/disk/GPU metrics unavailable".into());
        });
        self.maybe_start_service().await;
    }

    async fn maybe_start_service(&mut self) {
        let due = self.last_service_try.map(|t| t.elapsed() > Duration::from_secs(15)).unwrap_or(true);
        if !due {
            return;
        }
        self.last_service_try = Some(Instant::now());
        let mut cmd = tokio::process::Command::new("sc.exe");
        cmd.args(["start", SERVICE_NAME]);
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        cmd.creation_flags(CREATE_NO_WINDOW);
        let _ = cmd.spawn();
    }

    async fn ensure_agent(&mut self) {
        let due = self.last_agent_try.map(|t| t.elapsed() > Duration::from_secs(8)).unwrap_or(true);
        if !due {
            return;
        }
        let exe = {
            let local = paths::exe_dir().join("WallpaperAIUserAgent.exe");
            if local.is_file() {
                local
            } else {
                paths::app_home().join("WallpaperAIUserAgent.exe")
            }
        };
        if !exe.is_file() {
            if !self.agent_missing_warned {
                self.agent_missing_warned = true;
                tracing::warn!("WallpaperAIUserAgent.exe not found next to the GUI");
            }
            return;
        }
        self.last_agent_try = Some(Instant::now());
        let mut cmd = tokio::process::Command::new(&exe);
        cmd.current_dir(paths::app_home());
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        cmd.creation_flags(CREATE_NO_WINDOW);
        match cmd.spawn() {
            Ok(_) => tracing::info!("Started WallpaperAIUserAgent.exe"),
            Err(e) => tracing::warn!("Failed to start user agent: {e}"),
        }
    }

    async fn initial_load(&mut self) {
        self.fetch_settings().await;
        self.fetch_models().await;
        self.fetch_loras().await;
        self.fetch_devices().await;
        self.fetch_monitors().await;
        self.fetch_schedules().await;
        self.refresh_history().await;
        self.fetch_logs().await;
        self.push_settings_ui();
        self.push_schedules_ui();
        self.sync_theme();

        let first_run = !self.settings.first_run_done;
        let page = ui_get_page(&self.ui).await;
        ui_call(&self.ui, move |ui| {
            ui.set_first_run(first_run);
            if first_run && page == 0 {
                ui.set_current_page(5);
            }
        });
        if !first_run {
            if self.models.is_empty() {
                // Model list empty: guide the user to the setup page.
                let page = ui_get_page(&self.ui).await;
                if page == 0 {
                    ui_call(&self.ui, |ui| ui.set_current_page(5));
                }
            } else {
                self.finish_first_run().await;
            }
        } else if !self.models.is_empty() {
            self.finish_first_run().await;
        }
    }

    async fn finish_first_run(&mut self) {
        if self.settings.first_run_done {
            return;
        }
        let mut s = self.settings.clone();
        s.first_run_done = true;
        if let Ok(Response::Settings { settings }) = svc(Request::UpdateSettings { settings: s }).await {
            self.settings = settings;
        }
        ui_call(&self.ui, |ui| {
            ui.set_first_run(false);
            if ui.get_current_page() == 5 {
                ui.set_current_page(0);
            }
        });
    }

    // ------------------------------------------------------------- apply status

    async fn apply_status(&mut self, status: ServiceStatus) {
        self.scheduler_paused = status.scheduler_paused;
        self.active_job_id = status.active_job.as_ref().map(|j| j.id.clone());

        let agent_online = status.agent_online;
        let worker_alive = status.worker.alive;
        let active = status.active_job.clone();

        let (col, text) = if let Some(a) = &active {
            let suffix = if a.progress_total > 0 {
                format!(" {}/{}", a.progress_step, a.progress_total)
            } else {
                String::new()
            };
            (
                COLOR_ACCENT,
                format!(
                    "Generating{}{}",
                    suffix,
                    if agent_online { "" } else { " • agent offline" }
                ),
            )
        } else if worker_alive {
            if agent_online {
                (COLOR_OK, "Service: running".to_string())
            } else {
                (COLOR_WARN, "Service: running • agent offline".to_string())
            }
        } else {
            (COLOR_WARN, "Service: running • worker idle".to_string())
        };

        let (has_active, title, detail, progress) = match &active {
            Some(a) => (
                true,
                truncate(&a.params.prompt, 88),
                job_detail(a),
                progress_frac(a),
            ),
            None => (false, String::new(), String::new(), 0.0),
        };
        let status_info = build_status_info(&status);
        let sched_paused = status.scheduler_paused;

        ui_call(&self.ui, move |ui| {
            ui.set_service_available(true);
            ui.set_status_color(rgb(col));
            ui.set_status_text(text.into());
            ui.set_scheduler_paused(sched_paused);
            ui.set_has_active_job(has_active);
            ui.set_active_job_title(title.into());
            ui.set_active_job_detail(detail.into());
            ui.set_active_progress(progress);
            ui.set_status_info(status_info.into());
        });

        // Keep the desktop agent alive: it owns the interactive-session work.
        if !agent_online {
            self.ensure_agent().await;
        }

        // Terminal job notifications / preview.
        if let Some(lc) = status.last_completed_job.clone() {
            if self.last_completed_seen.as_deref() != Some(lc.id.as_str()) {
                self.last_completed_seen = Some(lc.id.clone());
                let first_look = !self.seen_first_status;
                let announce = !first_look;
                let show_preview = if first_look { status.active_job.is_none() } else { true };
                self.handle_terminal_job(lc, announce, show_preview).await;
            }
        }
        self.seen_first_status = true;
    }

    async fn handle_terminal_job(&mut self, job: Job, announce: bool, show_preview: bool) {
        match job.status {
            JobStatus::Completed => {
                // The service records the backend the worker actually used, not
                // the requested one (a CUDA request falls back to Vulkan/CPU on
                // machines without a CUDA engine). Surface it in the toast so a
                // fallback is visible immediately.
                let mut actual_backend: Option<String> = None;
                if show_preview {
                    self.refresh_history().await;
                    let rec = self
                        .history
                        .iter()
                        .find(|h| h.job_id == job.id || Some(&h.id) == job.history_id.as_ref())
                        .cloned();
                    if let Some(rec) = rec {
                        actual_backend = Some(rec.backend.clone()).filter(|b| !b.is_empty());
                        self.show_preview_record(rec, announce, false);
                    } else if let Some(path) = job.image_path.clone() {
                        self.spawn_preview(
                            path.clone(),
                            format!("Generated image"),
                            format!(
                                "{}×{} • {} steps • {}",
                                job.params.width,
                                job.params.height,
                                job.params.steps,
                                fmt_ms(job.elapsed_ms)
                            ),
                            job.params.prompt.clone(),
                            announce,
                            false,
                        );
                    }
                }
                if announce {
                    match actual_backend {
                        Some(backend) if backend != "auto" => {
                            self.toast(format!("Wallpaper generated ({backend})"))
                        }
                        _ => self.toast("Wallpaper generated"),
                    }
                }
            }
            JobStatus::Failed => {
                self.refresh_history().await;
                if announce {
                    self.toast(format!(
                        "Generation failed: {}",
                        truncate(job.error.as_deref().unwrap_or("unknown error"), 150)
                    ));
                }
            }
            JobStatus::Cancelled => {
                if announce {
                    self.toast("Generation cancelled");
                }
            }
            JobStatus::Interrupted => {
                self.refresh_history().await;
                if announce {
                    self.toast(format!(
                        "Generation interrupted: {}",
                        truncate(job.error.as_deref().unwrap_or("worker stopped"), 130)
                    ));
                }
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------- fetchers

    async fn fetch_settings(&mut self) {
        if let Ok(Response::Settings { settings }) = svc(Request::GetSettings).await {
            self.close_to_tray
                .store(settings.close_to_tray, std::sync::atomic::Ordering::Relaxed);
            self.selected_categories = settings.random_categories.iter().cloned().collect();
            self.settings = settings;
        }
    }

    fn push_settings_ui(&mut self) {
        self.default_loras_sel = lora_sel_from_refs(&self.settings.default_loras);
        self.gen_loras = lora_sel_from_refs(&self.settings.default_loras);
        let s = self.settings.clone();
        let devices = self.devices.clone();
        let monitors = self.monitors.clone();
        let cats: Vec<String> = RANDOM_CATEGORIES.iter().map(|c| c.to_string()).collect();
        let selected = self.selected_categories.clone();
        let quiet = s.quiet_mode;
        let desktop = desktop_gen_dims(&monitors);
        let (wtext, htext) = gen_default_dims(&s, desktop);
        let (dwidth, dheight) = match desktop {
            Some((w, h)) => (w.to_string(), h.to_string()),
            None => (String::new(), String::new()),
        };
        let fit = s.auto_fit_desktop;
        let upscale = s.upscale_to_desktop;
        let set_rows = lora_rows(&self.loras, &self.default_loras_sel);
        let gen_rows = lora_rows(&self.loras, &self.gen_loras);
        let sch_rows = lora_rows(&self.loras, &self.sch_loras);
        let loras_dir = self.loras_dir.clone();
        ui_call(&self.ui, move |ui| {
            apply_settings_to_ui(ui, &s, &devices, &monitors, &cats, &selected);
            // Generate page defaults.
            ui.set_prompt(s.prompt.clone().into());
            ui.set_negative_prompt(s.negative_prompt.clone().into());
            ui.set_width_text(wtext.into());
            ui.set_height_text(htext.into());
            ui.set_steps_text(s.steps.to_string().into());
            ui.set_cfg_text(format!("{:.1}", s.cfg_scale).into());
            ui.set_seed_text(s.seed.to_string().into());
            ui.set_sampler(s.sampler.clone().into());
            ui.set_backend(s.backend.clone().into());
            ui.set_quiet(quiet);
            ui.set_fit_desktop(fit);
            ui.set_upscale(upscale);
            ui.set_desktop_width_text(dwidth.into());
            ui.set_desktop_height_text(dheight.into());
            // LoRA library and selections.
            ui.set_loras(ModelRc::new(VecModel::from(set_rows)));
            ui.set_gen_loras(ModelRc::new(VecModel::from(gen_rows)));
            ui.set_sch_loras(ModelRc::new(VecModel::from(sch_rows)));
            ui.set_loras_dir(loras_dir.into());
        });
    }

    async fn fetch_loras(&mut self) {
        if let Ok(Response::Loras { loras, loras_dir }) = svc(Request::GetLoras).await {
            self.loras = loras;
            self.loras_dir = loras_dir;
            self.publish_loras_ui();
        }
    }

    /// Push the LoRA library rows for the Settings, Generate and Schedules
    /// forms without touching any other form fields.
    fn publish_loras_ui(&self) {
        let set_rows = lora_rows(&self.loras, &self.default_loras_sel);
        let gen_rows = lora_rows(&self.loras, &self.gen_loras);
        let sch_rows = lora_rows(&self.loras, &self.sch_loras);
        let loras_dir = self.loras_dir.clone();
        ui_call(&self.ui, move |ui| {
            ui.set_loras(ModelRc::new(VecModel::from(set_rows)));
            ui.set_gen_loras(ModelRc::new(VecModel::from(gen_rows)));
            ui.set_sch_loras(ModelRc::new(VecModel::from(sch_rows)));
            ui.set_loras_dir(loras_dir.into());
        });
    }

    async fn fetch_models(&mut self) {
        if let Ok(Response::Models { models, models_dir }) = svc(Request::GetModels).await {
            self.models = models;
            self.models_dir = models_dir;
            self.publish_models();
        }
    }

    fn publish_models(&self) {
        let default_id = self.settings.default_model_id.clone();
        let rows: Vec<ModelRow> = self
            .models
            .iter()
            .map(|m| ModelRow {
                id: m.id.clone().into(),
                name: m.file_name.clone().into(),
                size: fmt_size(m.size_bytes).into(),
                status: if m.status.is_empty() { "unverified".into() } else { m.status.clone().into() },
                message: m.message.clone().into(),
                is_default: m.id == default_id,
            })
            .collect();
        let default_name = self
            .models
            .iter()
            .find(|m| m.id == default_id)
            .map(|m| m.file_name.clone())
            .unwrap_or_else(|| "none".to_string());
        let models_dir = self.models_dir.clone();
        let has_default = self.models.iter().any(|m| m.id == default_id);
        ui_call(&self.ui, move |ui| {
            ui.set_models(ModelRc::new(VecModel::from(rows)));
            ui.set_models_dir(models_dir.into());
            ui.set_default_model_name(default_name.into());
            if !has_default {
                // default model name already falls back to "none"
            }
        });
    }

    async fn fetch_devices(&mut self) {
        if let Ok(Response::Devices { devices }) = svc_timeout(Request::GetDevices, Duration::from_secs(60)).await {
            self.devices = devices;
        }
    }

    async fn fetch_monitors(&mut self) {
        if let Ok(Response::Monitors { monitors }) = svc(Request::GetMonitors).await {
            let changed = monitors.len() != self.monitors.len()
                || monitors
                    .iter()
                    .zip(self.monitors.iter())
                    .any(|(a, b)| a.id != b.id || a.name != b.name);
            if changed {
                self.monitors = monitors;
                let rows: Vec<MonitorRow> = self
                    .monitors
                    .iter()
                    .map(|m| MonitorRow { id: m.id.clone().into(), name: m.name.clone().into() })
                    .collect();
                let desktop = desktop_gen_dims(&self.monitors);
                let (dwidth, dheight) = match desktop {
                    Some((w, h)) => (w.to_string(), h.to_string()),
                    None => (String::new(), String::new()),
                };
                let has_default_size = self.settings.width == 512 && self.settings.height == 512;
                ui_call(&self.ui, move |ui| {
                    ui.set_monitors(ModelRc::new(VecModel::from(rows)));
                    ui.set_desktop_width_text(dwidth.clone().into());
                    ui.set_desktop_height_text(dheight.clone().into());
                    if has_default_size && !dwidth.is_empty() {
                        // Untouched default size: keep the Generate page matched
                        // to the current desktop resolution.
                        let auto = ui.get_width_text() == "512" && ui.get_height_text() == "512";
                        if auto {
                            ui.set_width_text(dwidth.into());
                            ui.set_height_text(dheight.into());
                        }
                    }
                });
            }
        }
    }

    async fn fetch_metrics(&mut self) {
        if let Ok(Response::Metrics { metrics }) = svc(Request::GetSystemMetrics).await {
            let text = format!(
                "CPU {:.1}% • RAM {:.0} MB free of {} MB • idle {}s • power: {}",
                metrics.cpu_percent,
                metrics.avail_ram_mb,
                metrics.total_ram_mb,
                metrics.idle_secs,
                if metrics.on_battery {
                    match metrics.battery_percent {
                        Some(p) => format!("battery {p}%"),
                        None => "battery".to_string(),
                    }
                } else {
                    "AC".to_string()
                }
            );
            ui_call(&self.ui, move |ui| ui.set_metrics_text(text.into()));
        }
    }

    async fn fetch_app_metrics(&mut self) {
        if let Ok(Response::AppMetrics { metrics }) = svc(Request::GetAppMetrics).await {
            let text = format_app_metrics(&metrics);
            ui_call(&self.ui, move |ui| {
                ui.set_app_monitor_text(text.into());
            });
        }
    }

    async fn fetch_logs(&mut self) {
        if let Ok(Response::Logs { lines }) = svc(Request::GetLogs { lines: Some(300) }).await {
            let tail: Vec<SharedString> = lines.into_iter().rev().take(300).collect::<Vec<_>>().into_iter().rev().map(SharedString::from).collect();
            ui_call(&self.ui, move |ui| {
                ui.set_log_lines(ModelRc::new(VecModel::from(tail)));
            });
        }
    }

    async fn fetch_schedules(&mut self) {
        if let Ok(Response::Schedules { schedules }) = svc(Request::GetSchedules).await {
            self.schedules = schedules;
            self.push_schedules_ui();
        }
    }

    fn push_schedules_ui(&self) {
        let rows: Vec<ScheduleRow> = self
            .schedules
            .iter()
            .map(|s| ScheduleRow {
                id: s.id.clone().into(),
                name: s.name.clone().into(),
                mode: s.mode.clone().into(),
                summary: schedule_summary(s).into(),
                next: fmt_next_run(&s.next_run_at).into(),
                enabled: s.enabled,
            })
            .collect();
        ui_call(&self.ui, move |ui| {
            ui.set_schedules(ModelRc::new(VecModel::from(rows)));
        });
    }

    fn push_categories_ui(&self) {
        let rows: Vec<ToggleRow> = RANDOM_CATEGORIES
            .iter()
            .map(|c| ToggleRow {
                key: (*c).into(),
                label: (*c).into(),
                on: self.selected_categories.contains(*c),
            })
            .collect();
        ui_call(&self.ui, move |ui| {
            ui.set_categories(ModelRc::new(VecModel::from(rows)));
        });
    }

    async fn refresh_jobs(&mut self) {
        let jobs = match svc(Request::GetJobs { limit: Some(40) }).await {
            Ok(Response::Jobs { jobs }) => jobs,
            _ => return,
        };
        // The length prefix keeps an empty list's signature ("n=0;") distinct
        // from the cleared marker (""), so removing the last job refreshes UI.
        let sig: String = format!(
            "n={};{}",
            jobs.len(),
            jobs.iter()
                .map(|j| {
                    format!(
                        "{}|{}|{}|{}|{}|{}",
                        j.id,
                        j.status.as_str(),
                        j.stage,
                        j.progress_step,
                        j.progress_total,
                        if matches!(j.status, JobStatus::Running) { j.elapsed_ms / 1000 } else { 0 }
                    )
                })
                .collect::<Vec<_>>()
                .join(";")
        );
        if sig == self.last_jobs_sig {
            return;
        }
        self.last_jobs_sig = sig;

        let mut list = jobs;
        list.sort_by(|a, b| {
            let rank = |j: &Job| match j.status {
                JobStatus::Running => 0,
                JobStatus::Queued => 1,
                _ => 2,
            };
            rank(a)
                .cmp(&rank(b))
                .then_with(|| b.created_at.cmp(&a.created_at))
        });
        let rows: Vec<JobRow> = list
            .iter()
            .map(|j| {
                let terminal = j.status.is_terminal();
                JobRow {
                    id: j.id.clone().into(),
                    title: truncate(&j.params.prompt, 90).into(),
                    status: j.status.as_str().into(),
                    progress: if matches!(j.status, JobStatus::Running) { progress_frac(j) } else { 0.0 },
                    detail: job_detail(j).into(),
                    can_cancel: matches!(j.status, JobStatus::Running),
                    can_retry: terminal,
                    can_remove: terminal || matches!(j.status, JobStatus::Queued),
                }
            })
            .collect();
        ui_call(&self.ui, move |ui| {
            ui.set_jobs(ModelRc::new(VecModel::from(rows)));
        });
    }

    async fn refresh_history(&mut self) {
        let query = HistoryQuery {
            text: self.history_query.clone(),
            limit: 80,
            offset: 0,
        };
        let items = match svc(Request::GetHistory { query }).await {
            Ok(Response::History { items }) => items,
            _ => return,
        };
        // Length prefix: an empty result ("n=0;") must differ from the cleared
        // marker (""), otherwise a search with zero matches keeps stale rows.
        let sig: String = format!(
            "n={};{}",
            items.len(),
            items
                .iter()
                .map(|r| format!("{}|{}|{}", r.id, r.status, r.image_path))
                .collect::<Vec<_>>()
                .join(";")
        );
        if sig == self.last_hist_sig {
            return;
        }
        self.last_hist_sig = sig;
        self.history = items;
        let ids: HashSet<String> = self.history.iter().map(|r| r.id.clone()).collect();
        self.thumb_cache.retain(|k, _| ids.contains(k));
        self.publish_history();

        let missing: Vec<(String, String)> = self
            .history
            .iter()
            .filter(|r| !self.thumb_cache.contains_key(&r.id))
            .map(|r| (r.id.clone(), r.image_path.clone()))
            .collect();
        if !missing.is_empty() {
            let tx = self.tx.clone();
            tokio::task::spawn_blocking(move || {
                let mut loaded = Vec::new();
                for (id, path) in missing {
                    if let Some(raw) = decode_raw(&path, Some(200)) {
                        loaded.push((id, raw));
                    }
                }
                if !loaded.is_empty() {
                    let _ = tx.send(Msg::ThumbsReady(loaded));
                }
            });
        }
    }

    fn publish_history(&self) {
        let rows: Vec<HistPlain> = self
            .history
            .iter()
            .map(|r| HistPlain {
                id: r.id.clone(),
                prompt: truncate(&r.prompt, 400),
                meta: history_meta(r),
                path: r.image_path.clone(),
                status: r.status.clone(),
                thumb: self.thumb_cache.get(&r.id).cloned(),
            })
            .collect();
        ui_call(&self.ui, move |ui| {
            let slint_rows: Vec<HistoryRow> = rows
                .into_iter()
                .map(|p| HistoryRow {
                    id: p.id.into(),
                    prompt: p.prompt.into(),
                    meta: p.meta.into(),
                    path: p.path.into(),
                    status: p.status.into(),
                    thumb: p.thumb.map(|t| t.into_slint()).unwrap_or_default(),
                })
                .collect();
            ui.set_history(ModelRc::new(VecModel::from(slint_rows)));
        });
    }

    async fn on_thumbs_ready(&mut self, items: Vec<(String, RawImage)>) {
        let mut any = false;
        for (id, raw) in items {
            if !self.thumb_cache.contains_key(&id) {
                self.thumb_cache.insert(id, raw);
                any = true;
            }
        }
        if any {
            self.publish_history();
        }
    }

    // ------------------------------------------------------------- previews

    fn show_preview_record(&mut self, rec: HistoryRecord, announce: bool, navigate: bool) {
        let title = std::path::Path::new(&rec.image_path)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "Generated image".to_string());
        self.spawn_preview(
            rec.image_path.clone(),
            title,
            history_meta(&rec),
            rec.prompt.clone(),
            announce,
            navigate,
        );
    }

    fn spawn_preview(
        &mut self,
        path: String,
        title: String,
        meta: String,
        prompt: String,
        announce: bool,
        navigate: bool,
    ) {
        let tx = self.tx.clone();
        let path2 = path.clone();
        tokio::task::spawn_blocking(move || {
            if let Some(image) = decode_raw(&path2, None) {
                let _ = tx.send(Msg::PreviewReady {
                    path: path2,
                    title,
                    meta,
                    prompt,
                    image,
                    announce,
                    navigate,
                });
            }
        });
    }

    // ------------------------------------------------------------- handlers

    async fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Generate(form) => self.handle_generate(form).await,
            Msg::CancelActive => {
                let id = self.active_job_id.clone().unwrap_or_default();
                match svc(Request::CancelGeneration { job_id: id }).await {
                    Ok(_) => {
                        self.toast("Cancellation requested");
                    }
                    Err(e) => self.toast(e),
                }
                self.refresh_jobs().await;
            }
            Msg::RetryJob(id) => match svc(Request::RetryJob { job_id: id }).await {
                Ok(Response::Job { job }) => {
                    let _ = job;
                    self.toast("Job queued again");
                }
                Ok(_) => {}
                Err(e) => self.toast(e),
            },
            Msg::RemoveJob(id) => match svc(Request::RemoveJob { job_id: id }).await {
                Ok(_) => {
                    self.toast("Job removed");
                    self.last_jobs_sig.clear();
                    self.refresh_jobs().await;
                }
                Err(e) => self.toast(e),
            },
            Msg::ApplyPreview => {
                if self.preview_path.is_empty() {
                    self.toast("Generate or select an image first");
                } else {
                    self.apply_wallpaper(self.preview_path.clone()).await;
                }
            }
            Msg::ApplyHistory(id) => {
                if let Some(rec) = self.history.iter().find(|h| h.id == id).cloned() {
                    self.apply_wallpaper(rec.image_path).await;
                } else {
                    self.toast("The history entry no longer exists");
                }
            }
            Msg::CopyPrompt(text) => {
                if text.trim().is_empty() {
                    self.toast("Nothing to copy: the prompt is empty");
                } else {
                    match arboard::Clipboard::new().and_then(|mut c| c.set_text(text)) {
                        Ok(_) => self.toast("Prompt copied to the clipboard"),
                        Err(e) => self.toast(format!("Could not access the clipboard: {e}")),
                    }
                }
            }
            Msg::SaveImage => {
                if self.preview_path.is_empty() {
                    self.toast("Generate or select an image first");
                } else {
                    let src = PathBuf::from(&self.preview_path);
                    let name = src
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "wallpaper.png".to_string());
                    if let Some(dest) = rfd::FileDialog::new()
                        .set_title("Save wallpaper image")
                        .set_file_name(&name)
                        .add_filter("PNG image", &["png"])
                        .add_filter("JPEG image", &["jpg", "jpeg"])
                        .save_file()
                    {
                        match std::fs::copy(&src, &dest) {
                            Ok(_) => self.toast(format!("Image saved to {}", dest.display())),
                            Err(e) => self.toast(format!("Could not save the image: {e}")),
                        }
                    }
                }
            }
            Msg::CopyImage => {
                if self.preview_path.is_empty() {
                    self.toast("Generate or select an image first");
                } else {
                    match image::open(&self.preview_path) {
                        Ok(img) => {
                            let rgba = img.to_rgba8();
                            let (w, h) = (rgba.width() as usize, rgba.height() as usize);
                            let data = arboard::ImageData {
                                width: w,
                                height: h,
                                bytes: std::borrow::Cow::Owned(rgba.into_raw()),
                            };
                            match arboard::Clipboard::new().and_then(|mut c| c.set_image(data)) {
                                Ok(_) => self.toast("Image copied to the clipboard"),
                                Err(e) => self.toast(format!("Could not copy the image: {e}")),
                            }
                        }
                        Err(e) => self.toast(format!("Could not read the image: {e}")),
                    }
                }
            }
            Msg::ViewDetails(text) => {
                rfd::MessageDialog::new()
                    .set_title("Image details")
                    .set_description(&text)
                    .set_level(rfd::MessageLevel::Info)
                    .set_buttons(rfd::MessageButtons::Ok)
                    .show();
            }
            Msg::OpenFolder(kind) => {
                let dir = match kind {
                    FolderKind::Images => paths::user_data_dir().join("images"),
                    FolderKind::Models => {
                        if self.models_dir.is_empty() {
                            paths::user_data_dir().join("models")
                        } else {
                            PathBuf::from(&self.models_dir)
                        }
                    }
                    FolderKind::Loras => {
                        if self.loras_dir.is_empty() {
                            paths::loras_dir()
                        } else {
                            PathBuf::from(&self.loras_dir)
                        }
                    }
                };
                let _ = std::fs::create_dir_all(&dir);
                match std::process::Command::new("explorer.exe").arg(&dir).spawn() {
                    Ok(_) => {}
                    Err(e) => self.toast(format!("Could not open the folder: {e}")),
                }
            }
            Msg::SelectHistory(id) => {
                if let Some(rec) = self.history.iter().find(|h| h.id == id).cloned() {
                    // "Show" opens the Generate page so the user actually sees
                    // the preview that was loaded for the history entry.
                    self.show_preview_record(rec, false, true);
                }
            }
            Msg::DeleteHistory(id) => {
                match svc(Request::DeleteHistory { id: id.clone(), delete_file: true }).await {
                    Ok(_) => {
                        if let Some(rec) = self.history.iter().find(|h| h.id == id) {
                            if rec.image_path == self.preview_path {
                                self.preview_path.clear();
                                ui_call(&self.ui, |ui| {
                                    ui.set_has_preview(false);
                                    ui.set_preview_path("".into());
                                    ui.set_preview_title("".into());
                                    ui.set_preview_meta("".into());
                                    ui.set_preview_prompt("".into());
                                });
                            }
                        }
                        self.last_hist_sig.clear();
                        self.refresh_history().await;
                        self.toast("History entry deleted (image file removed)");
                    }
                    Err(e) => self.toast(e),
                }
            }
            Msg::SearchHistory(text) => {
                if text != self.history_query {
                    self.history_query = text;
                    self.last_hist_sig.clear();
                    self.refresh_history().await;
                }
            }
            Msg::NewSchedule => {
                self.edit_schedule_id.clear();
                self.sch_loras = lora_sel_from_refs(&self.settings.default_loras);
                ui_call(&self.ui, move |ui| apply_schedule_form_new(ui));
                self.publish_loras_ui();
            }
            Msg::EditSchedule(id) => {
                if self.schedules.iter().all(|s| s.id != id) {
                    self.fetch_schedules().await;
                }
                if let Some(s) = self.schedules.iter().find(|s| s.id == id).cloned() {
                    self.edit_schedule_id = s.id.clone();
                    let sel = match &s.params.loras {
                        Some(list) => lora_sel_from_refs(list),
                        None => lora_sel_from_refs(&self.settings.default_loras),
                    };
                    self.sch_loras = sel;
                    let s2 = s.clone();
                    ui_call(&self.ui, move |ui| apply_schedule_to_form(ui, &s2));
                    self.publish_loras_ui();
                } else {
                    self.toast("Schedule not found");
                }
            }
            Msg::SaveSchedule(form) => self.save_schedule(form).await,
            Msg::RunSchedule(id) => match svc(Request::RunScheduleNow { id }).await {
                Ok(_) => {
                    self.toast("Schedule queued for immediate execution");
                    self.last_jobs_sig.clear();
                    self.refresh_jobs().await;
                }
                Err(e) => self.toast(e),
            },
            Msg::DeleteSchedule(id) => match svc(Request::DeleteSchedule { id: id.clone() }).await {
                Ok(_) => {
                    self.schedules.retain(|s| s.id != id);
                    if self.edit_schedule_id == id {
                        self.edit_schedule_id.clear();
                        ui_call(&self.ui, move |ui| apply_schedule_form_new(ui));
                    }
                    self.push_schedules_ui();
                    self.toast("Schedule deleted");
                }
                Err(e) => self.toast(e),
            },
            Msg::ToggleCategory(key) => {
                if self.selected_categories.contains(&key) {
                    self.selected_categories.remove(&key);
                } else {
                    self.selected_categories.insert(key);
                }
                self.push_categories_ui();
            }
            Msg::TogglePause => {
                let paused = !self.scheduler_paused;
                match svc(Request::PauseScheduling { paused }).await {
                    Ok(_) => {
                        self.scheduler_paused = paused;
                        ui_call(&self.ui, move |ui| ui.set_scheduler_paused(paused));
                        self.toast(if paused {
                            "Scheduler paused: scheduled jobs will not start"
                        } else {
                            "Scheduler resumed"
                        });
                    }
                    Err(e) => self.toast(e),
                }
            }
            Msg::ImportModel(path) => self.start_import(path),
            Msg::ImportFinished { ok, message } => {
                if ok {
                    self.fetch_models().await;
                    let old_default = self.settings.default_model_id.clone();
                    self.fetch_settings().await;
                    self.push_settings_ui();
                    if self.settings.default_model_id != old_default {
                        self.publish_models();
                    }
                    self.toast(format!("Model imported and validated: {message}"));
                    self.finish_first_run().await;
                } else {
                    self.fetch_models().await;
                    self.toast(format!("Model import failed: {message}"));
                }
            }
            Msg::SetDefaultModel(id) => {
                let mut s = self.settings.clone();
                s.default_model_id = id;
                match svc(Request::UpdateSettings { settings: s }).await {
                    Ok(Response::Settings { settings }) => {
                        self.settings = settings;
                        self.publish_models();
                        self.toast("Default model updated");
                    }
                    Ok(_) => {}
                    Err(e) => self.toast(e),
                }
            }
            Msg::ProbeModel(id) => self.start_probe(id),
            Msg::ProbeFinished { ok, message } => {
                self.fetch_models().await;
                if ok {
                    self.toast(format!("Model validated: {message}"));
                } else {
                    self.toast(format!("Validation failed: {message}"));
                }
            }
            Msg::RemoveModel(id) => match svc(Request::RemoveModel { model_id: id }).await {
                Ok(Response::Models { models, models_dir }) => {
                    self.models = models;
                    self.models_dir = models_dir;
                    self.fetch_settings().await;
                    self.publish_models();
                    self.toast("Model removed from the library");
                }
                Ok(_) => {}
                Err(e) => self.toast(e),
            },
            Msg::SaveSettings(form) => self.save_settings(form).await,
            Msg::ReloadSettings => {
                self.fetch_settings().await;
                self.fetch_loras().await;
                self.push_settings_ui();
                self.push_categories_ui();
                self.publish_models();
                self.sync_theme();
                self.toast("Settings reloaded from the service");
            }
            Msg::RefreshAll => {
                ui_call(&self.ui, |ui| ui.set_toast("Refreshing…".into()));
                self.connected = false; // force reconnect toast/state recompute
                self.loaded = false;
                self.last_jobs_sig.clear();
                self.last_hist_sig.clear();
                self.on_tick().await;
            }
            Msg::RestartWorker => match svc(Request::RestartWorker).await {
                Ok(_) => self.toast("Inference worker restart requested"),
                Err(e) => self.toast(e),
            },
            Msg::RestoreWallpaper => match svc(Request::RestorePreviousWallpaper).await {
                Ok(_) => self.toast("Previous wallpaper restore requested"),
                Err(e) => self.toast(e),
            },
            Msg::ToggleGenLora(id) => {
                toggle_lora_sel(&mut self.gen_loras, &id);
                self.publish_loras_ui();
            }
            Msg::SetGenLoraWeight(id, w) => {
                set_lora_sel_weight(&mut self.gen_loras, &id, &w);
            }
            Msg::ToggleSchLora(id) => {
                toggle_lora_sel(&mut self.sch_loras, &id);
                self.publish_loras_ui();
            }
            Msg::SetSchLoraWeight(id, w) => {
                set_lora_sel_weight(&mut self.sch_loras, &id, &w);
            }
            Msg::ToggleLora(id) => {
                toggle_lora_sel(&mut self.default_loras_sel, &id);
                self.publish_loras_ui();
            }
            Msg::SetLoraWeight(id, w) => {
                set_lora_sel_weight(&mut self.default_loras_sel, &id, &w);
            }
            Msg::ImportLora(path) => self.start_import_lora(path),
            Msg::RemoveLora(id) => match svc(Request::RemoveLora { lora_id: id.clone() }).await {
                Ok(Response::Loras { loras, loras_dir }) => {
                    self.loras = loras;
                    self.loras_dir = loras_dir;
                    self.fetch_settings().await;
                    self.gen_loras.retain(|(i, _)| *i != id);
                    self.sch_loras.retain(|(i, _)| *i != id);
                    self.push_settings_ui();
                    self.fetch_schedules().await;
                    self.fetch_loras().await;
                    self.toast("LoRA adapter removed");
                }
                Ok(_) => self.toast("Unexpected response from the service"),
                Err(e) => self.toast(e),
            },
            Msg::LoraOpFinished { ok, message } => {
                self.fetch_loras().await;
                if ok {
                    self.toast(format!("LoRA imported: {message}"));
                } else {
                    self.toast(format!("LoRA import failed: {message}"));
                }
            }
            Msg::PreviewReady {
                path,
                title,
                meta,
                prompt,
                image,
                announce,
                navigate,
            } => {
                self.preview_path = path.clone();
                let path_s = path.clone();
                ui_call(&self.ui, move |ui| {
                    ui.set_preview(image.into_slint());
                    ui.set_has_preview(true);
                    ui.set_preview_path(path_s.into());
                    ui.set_preview_title(title.into());
                    ui.set_preview_meta(meta.into());
                    ui.set_preview_prompt(prompt.into());
                    if navigate {
                        ui.set_current_page(0);
                    }
                });
                if announce {
                    self.toast("Wallpaper generated");
                }
            }
            Msg::ThumbsReady(items) => self.on_thumbs_ready(items).await,
        }
    }

    async fn apply_wallpaper(&mut self, path: String) {
        match svc(Request::ApplyWallpaper { path, fit: None, monitor_id: None }).await {
            Ok(_) => self.toast("Wallpaper apply requested — the desktop agent will apply it in a moment"),
            Err(e) => self.toast(e),
        }
    }

    async fn handle_generate(&mut self, form: GenerateForm) {
        // LoRA weights typed by the user live in the raw selection; the Slint
        // row model is not mutated by text edits, so use the raw selection.
        let mut form = form;
        form.loras = self.gen_loras.clone();
        let params = match build_generation_params(&form, &self.settings) {
            Ok(p) => p,
            Err(e) => {
                self.toast(e);
                return;
            }
        };
        ui_call(&self.ui, |ui| ui.set_busy(true));
        let res = svc(Request::GenerateImage { params, priority: Some(0) }).await;
        ui_call(&self.ui, |ui| ui.set_busy(false));
        match res {
            Ok(Response::Job { job }) => {
                tracing::info!("Queued generation job {} ({}x{} x{} steps)", job.id, job.params.width, job.params.height, job.params.steps);
                self.toast("Generation queued");
                self.finish_first_run().await;
            }
            Ok(_) => self.toast("Unexpected response from the service"),
            Err(e) => self.toast(e),
        }
        self.last_jobs_sig.clear();
        self.on_tick().await;
    }

    async fn save_settings(&mut self, form: SettingsForm) {
        let mut form = form;
        form.default_loras = self.default_loras_sel.clone();
        let has_models = !self.models.is_empty();
        let new_settings = match merge_settings_form(&self.settings, &form, has_models) {
            Ok(s) => s,
            Err(e) => {
                self.toast(e);
                return;
            }
        };
        match svc(Request::UpdateSettings { settings: new_settings }).await {
            Ok(Response::Settings { settings }) => {
                self.close_to_tray
                    .store(settings.close_to_tray, std::sync::atomic::Ordering::Relaxed);
                self.selected_categories = settings.random_categories.iter().cloned().collect();
                self.settings = settings;
                self.push_settings_ui();
                self.push_categories_ui();
                self.publish_models();
                self.sync_theme();
                self.fetch_devices().await;
                self.push_settings_ui_after_devices();
                self.fetch_schedules().await;
                ui_call(&self.ui, |ui| ui.set_first_run(false));
                self.toast("Settings saved");
            }
            Ok(_) => self.toast("Unexpected response from the service"),
            Err(e) => self.toast(e),
        }
    }

    fn push_settings_ui_after_devices(&self) {
        // Refresh the device summary only; don't reset the generate page again
        // for fields the user may be editing.
        let s = self.settings.clone();
        let devices = self.devices.clone();
        let summary = device_summary(&s, &devices);
        let list = device_list(&devices);
        ui_call(&self.ui, move |ui| {
            ui.set_set_device_summary(summary.into());
            ui.set_set_device_list(list.into());
        });
    }

    async fn save_schedule(&mut self, form: ScheduleForm) {
        let mut form = form;
        form.loras = self.sch_loras.clone();
        let mode = form.mode.clone();
        let interval = if form.interval.trim().is_empty() { 1440 } else { match parse_u32(&form.interval, "Interval") { Ok(v) => v, Err(e) => { self.toast(e); return; } } };
        let width = match parse_opt_u32(&form.width, "Width") { Ok(v) => v, Err(e) => { self.toast(e); return; } };
        let height = match parse_opt_u32(&form.height, "Height") { Ok(v) => v, Err(e) => { self.toast(e); return; } };
        let steps = match parse_opt_u32(&form.steps, "Steps") { Ok(v) => v, Err(e) => { self.toast(e); return; } };

        let mut params = ScheduleParams::default();
        params.date = form.date.trim().to_string();
        params.time = if form.time.trim().is_empty() { "09:00".into() } else { form.time.trim().to_string() };
        params.weekdays = form.weekdays.clone();
        params.season = if form.season.is_empty() { "auto".into() } else { form.season.clone() };
        params.interval_minutes = interval;
        params.quiet = form.quiet;
        params.apply_wallpaper = form.apply;
        params.width = width;
        params.height = height;
        params.steps = steps;
        params.backend = {
            let b = form.backend.trim().to_ascii_lowercase();
            if b.is_empty() {
                None
            } else {
                Some(b)
            }
        };
        params.model_id = {
            let m = form.model.trim().to_string();
            if m.is_empty() {
                None
            } else {
                Some(m)
            }
        };
        params.loras = if form.lora_default {
            None
        } else {
            let mut list = Vec::new();
            for (id, w) in &form.loras {
                let weight = if w.trim().is_empty() {
                    1.0
                } else {
                    match parse_f32(w, "LoRA weight") {
                        Ok(v) => v,
                        Err(e) => {
                            self.toast(e);
                            return;
                        }
                    }
                };
                let l = LoraRef::new(id.clone(), weight);
                if let Err(e) = l.validate() {
                    self.toast(e);
                    return;
                }
                list.push(l);
            }
            Some(list)
        };
        params.require_idle = form.require_idle;
        params.min_idle_minutes = if form.require_idle && !form.min_idle.trim().is_empty() {
            match parse_u32(&form.min_idle, "Minimum idle minutes") {
                Ok(v) => Some(v),
                Err(e) => {
                    self.toast(e);
                    return;
                }
            }
        } else {
            None
        };
        params.require_locked = form.require_locked;
        params.max_cpu_percent = if form.max_cpu.trim().is_empty() {
            0.0
        } else {
            match parse_f32(&form.max_cpu, "Max CPU %") {
                Ok(v) => v,
                Err(e) => {
                    self.toast(e);
                    return;
                }
            }
        };
        params.min_free_ram_mb = if form.min_ram.trim().is_empty() {
            0
        } else {
            match parse_u64(&form.min_ram, "Minimum free RAM MB") {
                Ok(v) => v,
                Err(e) => {
                    self.toast(e);
                    return;
                }
            }
        };

        let (schedule_prompt, custom_prompt) = if mode == "random" {
            (
                String::new(),
                if form.prompt.trim().is_empty() { None } else { Some(form.prompt.trim().to_string()) },
            )
        } else {
            (form.prompt.trim().to_string(), None)
        };
        params.custom_prompt = custom_prompt;

        let schedule = Schedule {
            id: form.id.clone(),
            name: form.name.trim().to_string(),
            mode: mode.clone(),
            enabled: form.enabled,
            prompt: schedule_prompt,
            negative_prompt: form.negative.trim().to_string(),
            params,
            next_run_at: None,
            last_run_at: None,
            created_at: String::new(),
        };
        if let Err(e) = schedule.validate() {
            self.toast(e);
            return;
        }
        let creating = schedule.id.is_empty();
        let req = if creating {
            Request::CreateSchedule { schedule }
        } else {
            Request::UpdateSchedule { schedule }
        };
        match svc(req).await {
            Ok(Response::Schedules { schedules }) => {
                self.schedules = schedules;
                self.push_schedules_ui();
                self.edit_schedule_id.clear();
                self.sch_loras = lora_sel_from_refs(&self.settings.default_loras);
                ui_call(&self.ui, move |ui| apply_schedule_form_new(ui));
                self.publish_loras_ui();
                self.toast(if creating { "Schedule created" } else { "Schedule updated" });
            }
            Ok(_) => self.toast("Unexpected response from the service"),
            Err(e) => self.toast(e),
        }
    }

    fn start_import(&mut self, path: String) {
        let tx = self.tx.clone();
        self.toast("Importing model and validating it with the inference engine…");
        tokio::spawn(async move {
            let res = svc_timeout(Request::ImportModel { path }, Duration::from_secs(900)).await;
            let (ok, message) = match res {
                Ok(Response::Models { models, .. }) => {
                    let name = models
                        .last()
                        .map(|m| format!("{} ({})", m.file_name, if m.status.is_empty() { "unverified" } else { &m.status }))
                        .unwrap_or_else(|| "model".to_string());
                    (true, name)
                }
                Ok(_) => (true, "model registered".to_string()),
                Err(e) => (false, e),
            };
            let _ = tx.send(Msg::ImportFinished { ok, message });
        });
    }

    fn start_import_lora(&mut self, path: String) {
        let tx = self.tx.clone();
        self.toast("Importing LoRA adapter…");
        tokio::spawn(async move {
            let res = svc_timeout(Request::ImportLora { path }, Duration::from_secs(300)).await;
            let (ok, message) = match res {
                Ok(Response::Loras { loras, .. }) => {
                    let name = loras
                        .last()
                        .map(|l| format!("{} ({})", l.name, if l.status.is_empty() { "unverified" } else { &l.status }))
                        .unwrap_or_else(|| "LoRA adapter".to_string());
                    (true, name)
                }
                Ok(_) => (true, "LoRA adapter registered".to_string()),
                Err(e) => (false, e),
            };
            let _ = tx.send(Msg::LoraOpFinished { ok, message });
        });
    }

    fn start_probe(&mut self, id: String) {
        let tx = self.tx.clone();
        self.toast("Validating the model with the inference engine (this can take a while)…");
        tokio::spawn(async move {
            let res = svc_timeout(Request::ProbeModel { model_id: id }, Duration::from_secs(700)).await;
            let (ok, message) = match res {
                Ok(Response::ProbeResult { ok, model_name, message }) => {
                    let msg = if message.is_empty() {
                        if ok { format!("loaded as {model_name}") } else { "the engine could not load the model".to_string() }
                    } else {
                        message
                    };
                    (ok, msg)
                }
                Ok(_) => (false, "unexpected response from the service".to_string()),
                Err(e) => (false, e),
            };
            let _ = tx.send(Msg::ProbeFinished { ok, message });
        });
    }
}

async fn ui_get_page(ui: &Weak<AppWindow>) -> i32 {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let ui2 = ui.clone();
    if slint::invoke_from_event_loop(move || {
        let page = ui2.upgrade().map(|u| u.get_current_page()).unwrap_or(0);
        let _ = tx.send(page);
    })
    .is_err()
    {
        return 0;
    }
    rx.await.unwrap_or(0)
}

fn build_status_info(s: &ServiceStatus) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "Service: Running (v{}) — uptime {} — host {}\n",
        s.version,
        fmt_uptime(s.uptime_secs),
        s.service_host
    ));
    out.push_str(&format!(
        "Worker: {} — stage: {} — restarts: {} — loaded model: {}\n",
        if s.worker.alive { format!("alive (pid {})", s.worker.pid.unwrap_or(0)) } else { "not running".to_string() },
        if s.worker.stage.is_empty() { "idle" } else { &s.worker.stage },
        s.worker.restarts,
        s.worker.loaded_model.as_deref().unwrap_or("none")
    ));
    if let Some(err) = &s.worker.last_error {
        out.push_str(&format!("Worker last error: {err}\n"));
    }
    match &s.active_job {
        Some(a) => out.push_str(&format!(
            "Active job: {} — {} ({}) — {}×{} • {} steps • {} elapsed\n",
            a.id,
            a.stage,
            truncate(&a.params.prompt, 60),
            a.params.width,
            a.params.height,
            a.params.steps,
            fmt_ms(a.elapsed_ms)
        )),
        None => out.push_str("Active job: none\n"),
    }
    out.push_str(&format!("Queue: {} job(s) waiting\n", s.queued_jobs.len()));
    out.push_str(&format!(
        "Scheduler: {}\n",
        if s.scheduler_paused { "paused" } else { "active" }
    ));
    out.push_str(&format!(
        "Desktop agent: {}\n",
        if s.agent_online { "online (interactive session)" } else { "offline (wallpaper apply is queued until it is running)" }
    ));
    out.push_str(&format!(
        "Interactive user: {}{}\n",
        if s.active_user.is_empty() {
            "none".to_string()
        } else {
            format!(
                "{} (session {}){}",
                s.active_user,
                s.active_session.unwrap_or(0),
                if s.session_locked { " — desktop locked" } else { "" }
            )
        },
        if s.presence_detail.is_empty() || s.active_user.is_empty() {
            String::new()
        } else {
            format!(" — {}", s.presence_detail)
        }
    ));
    out.push_str(&format!(
        "Wallpaper: {}{}{}\n",
        s.wallpaper
            .last_applied_path
            .as_deref()
            .map(|p| format!("last applied {} at {}", std::path::Path::new(p).file_name().and_then(|n| n.to_str()).unwrap_or(p), s.wallpaper.last_applied_at.clone().map(|t| local_time(&t)).unwrap_or_default()))
            .unwrap_or_else(|| "not applied yet".to_string()),
        if s.wallpaper.pending { " — apply pending" } else { "" },
        s.wallpaper.last_error.as_deref().map(|e| format!(" — last error: {e}")).unwrap_or_default()
    ));
    out.push_str(&format!("Backend: {}\n", s.device_summary));
    out.push_str(&format!("Model: {}", s.model_summary));
    out
}

fn device_summary(s: &Settings, devices: &[DeviceInfo]) -> String {
    if !s.device.trim().is_empty() {
        if let Some(d) = devices
            .iter()
            .find(|d| d.id.eq_ignore_ascii_case(&s.device) || d.name.eq_ignore_ascii_case(&s.device))
        {
            return d.description.clone();
        }
        return format!("{} (not detected)", s.device);
    }
    if let Some(d) = devices.iter().find(|d| s.backend == "auto" || d.backend == s.backend) {
        return d.description.clone();
    }
    if devices.is_empty() {
        "no devices detected".to_string()
    } else {
        format!("automatic ({})", devices[0].id)
    }
}

fn device_list(devices: &[DeviceInfo]) -> String {
    devices
        .iter()
        .map(|d| format!("{} = {}", d.id, d.description))
        .collect::<Vec<_>>()
        .join("; ")
}

fn schedule_summary(s: &Schedule) -> String {
    let p = &s.params;
    let when = match s.mode.as_str() {
        "once" => format!("{} {}", p.date, p.time),
        "daily" | "weekly" | "seasonal" => format!("at {}", p.time),
        "random" | "interval" => format!("every {} min", p.interval_minutes),
        _ => String::new(),
    };
    let prompt = match s.mode.as_str() {
        "random" => p
            .custom_prompt
            .clone()
            .filter(|x| !x.trim().is_empty())
            .unwrap_or_else(|| "random prompt from selected categories".to_string()),
        "seasonal" => {
            if s.prompt.trim().is_empty() {
                format!("built-in seasonal prompt ({})", p.season)
            } else {
                s.prompt.clone()
            }
        }
        _ => s.prompt.clone(),
    };
    let flags = format!(
        "{}{}{}{}{}{}{}",
        if p.quiet { " • quiet" } else { "" },
        if p.apply_wallpaper { " • apply" } else { "" },
        p.backend
            .as_ref()
            .map(|b| format!(" • backend {}", b))
            .unwrap_or_default(),
        if p.model_id.is_some() { " • custom model" } else { "" },
        if p.loras.is_some() { " • custom LoRA" } else { "" },
        if p.require_idle {
            format!(
                " • idle {}m",
                p.min_idle_minutes.map(|v| v.to_string()).unwrap_or_else(|| "global".into())
            )
        } else {
            String::new()
        },
        if p.require_locked { " • locked" } else { "" }
    );
    format!("{} • {}{} • {}", s.mode, when, flags, truncate(&prompt, 60))
}

fn fmt_next_run(next: &Option<String>) -> String {
    match next.as_ref().and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok()) {
        Some(d) => d.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string(),
        None => "—".to_string(),
    }
}

// ===========================================================================
// UI state population helpers (always called on the UI thread)
// ===========================================================================

fn apply_settings_to_ui(
    ui: &AppWindow,
    s: &Settings,
    devices: &[DeviceInfo],
    monitors: &[MonitorInfo],
    categories: &[String],
    selected: &BTreeSet<String>,
) {
    ui.set_theme(s.theme.clone().into());
    ui.set_set_prompt(s.prompt.clone().into());
    ui.set_set_negative(s.negative_prompt.clone().into());
    ui.set_set_width(s.width.to_string().into());
    ui.set_set_height(s.height.to_string().into());
    ui.set_set_steps(s.steps.to_string().into());
    ui.set_set_cfg(format!("{:.1}", s.cfg_scale).into());
    ui.set_set_seed(s.seed.to_string().into());
    ui.set_set_backend(s.backend.clone().into());
    ui.set_set_device(s.device.clone().into());
    ui.set_set_threads(s.cpu_threads.to_string().into());
    ui.set_set_cpu_cores(s.cpu_cores.clone().into());
    ui.set_set_vae(s.vae_path.clone().into());
    ui.set_set_sampler(s.sampler.clone().into());
    ui.set_set_scheduler(s.scheduler.clone().into());
    ui.set_set_fit(s.wallpaper_fit.clone().into());
    ui.set_set_monitor(s.wallpaper_monitor.clone().into());
    ui.set_set_device_summary(device_summary(s, devices).into());
    ui.set_set_device_list(device_list(devices).into());
    ui.set_set_rotation_enabled(s.rotation_enabled);
    ui.set_set_rotation_interval(s.rotation_interval_minutes.to_string().into());
    ui.set_set_apply_manual(s.apply_after_manual);
    ui.set_set_apply_scheduled(s.apply_after_scheduled);
    ui.set_set_quiet_mode(s.quiet_mode);
    ui.set_set_quiet_threads(s.quiet_threads.to_string().into());
    ui.set_set_quiet_low_prio(s.quiet_low_priority);
    ui.set_set_quiet_mem(s.quiet_memory_limit_mb.to_string().into());
    ui.set_set_quiet_gpu(s.quiet_gpu_limit_mb.to_string().into());
    ui.set_set_away_minutes(s.away_minutes.to_string().into());
    ui.set_set_idle_enabled(s.idle_generation_enabled);
    ui.set_set_idle_cpu(format!("{:.0}", s.idle_cpu_below).into());
    ui.set_set_idle_minutes(s.idle_minutes.to_string().into());
    ui.set_set_idle_ram(s.idle_min_free_ram_mb.to_string().into());
    ui.set_set_pause_battery(s.pause_on_battery);
    ui.set_set_notifications(s.notifications_enabled);
    ui.set_set_close_tray(s.close_to_tray);
    ui.set_set_low_priority(s.low_priority);
    ui.set_set_hemisphere(s.hemisphere.clone().into());
    ui.set_set_season_override(s.season_override.clone().into());
    ui.set_set_auto_fit(s.auto_fit_desktop);
    ui.set_set_upscale(s.upscale_to_desktop);
    ui.set_set_lock_generation(s.lock_generation_enabled);
    ui.set_set_device_list(device_list(devices).into());
    ui.set_settings_loaded(true);

    let mon_rows: Vec<MonitorRow> = monitors
        .iter()
        .map(|m| MonitorRow { id: m.id.clone().into(), name: m.name.clone().into() })
        .collect();
    ui.set_monitors(ModelRc::new(VecModel::from(mon_rows)));

    let cat_rows: Vec<ToggleRow> = categories
        .iter()
        .map(|c| ToggleRow {
            key: c.as_str().into(),
            label: c.as_str().into(),
            on: selected.contains(c),
        })
        .collect();
    ui.set_categories(ModelRc::new(VecModel::from(cat_rows)));
}

fn apply_schedule_form_new(ui: &AppWindow) {
    ui.set_editing_schedule_id("".into());
    ui.set_sch_name("".into());
    ui.set_sch_mode("daily".into());
    ui.set_sch_prompt("".into());
    ui.set_sch_negative("".into());
    ui.set_sch_time("09:00".into());
    let tomorrow = (chrono::Local::now() + chrono::Duration::days(1)).format("%Y-%m-%d").to_string();
    ui.set_sch_date(tomorrow.into());
    ui.set_sch_interval("1440".into());
    ui.set_sch_season("auto".into());
    ui.set_sch_width("".into());
    ui.set_sch_height("".into());
    ui.set_sch_steps("".into());
    ui.set_sch_mon(true);
    ui.set_sch_tue(true);
    ui.set_sch_wed(true);
    ui.set_sch_thu(true);
    ui.set_sch_fri(true);
    ui.set_sch_sat(true);
    ui.set_sch_sun(true);
    ui.set_sch_quiet(true);
    ui.set_sch_apply(true);
    ui.set_sch_enabled(true);
    ui.set_sch_backend("".into());
    ui.set_sch_model("".into());
    ui.set_sch_lora_default(true);
    ui.set_sch_require_idle(false);
    ui.set_sch_min_idle("".into());
    ui.set_sch_require_locked(false);
    ui.set_sch_max_cpu("".into());
    ui.set_sch_min_ram("".into());
}

fn apply_schedule_to_form(ui: &AppWindow, s: &Schedule) {
    let p = &s.params;
    ui.set_editing_schedule_id(s.id.clone().into());
    ui.set_sch_name(s.name.clone().into());
    ui.set_sch_mode(s.mode.clone().into());
    let prompt = if s.mode == "random" {
        p.custom_prompt.clone().unwrap_or_default()
    } else {
        s.prompt.clone()
    };
    ui.set_sch_prompt(prompt.into());
    ui.set_sch_negative(s.negative_prompt.clone().into());
    ui.set_sch_time(if p.time.is_empty() { "09:00".to_string() } else { p.time.clone() }.into());
    ui.set_sch_date(p.date.clone().into());
    ui.set_sch_interval(if p.interval_minutes == 0 { 1440 } else { p.interval_minutes }.to_string().into());
    ui.set_sch_season(if p.season.is_empty() { "auto".to_string() } else { p.season.clone() }.into());
    ui.set_sch_width(p.width.map(|v| v.to_string()).unwrap_or_default().into());
    ui.set_sch_height(p.height.map(|v| v.to_string()).unwrap_or_default().into());
    ui.set_sch_steps(p.steps.map(|v| v.to_string()).unwrap_or_default().into());
    let has = |d: u32| p.weekdays.is_empty() || p.weekdays.contains(&d);
    ui.set_sch_mon(has(1));
    ui.set_sch_tue(has(2));
    ui.set_sch_wed(has(3));
    ui.set_sch_thu(has(4));
    ui.set_sch_fri(has(5));
    ui.set_sch_sat(has(6));
    ui.set_sch_sun(has(7));
    ui.set_sch_quiet(p.quiet);
    ui.set_sch_apply(p.apply_wallpaper);
    ui.set_sch_enabled(s.enabled);
    ui.set_sch_backend(p.backend.clone().unwrap_or_default().into());
    ui.set_sch_model(p.model_id.clone().unwrap_or_default().into());
    ui.set_sch_lora_default(p.loras.is_none());
    ui.set_sch_require_idle(p.require_idle);
    ui.set_sch_min_idle(p.min_idle_minutes.map(|v| v.to_string()).unwrap_or_default().into());
    ui.set_sch_require_locked(p.require_locked);
    ui.set_sch_max_cpu(
        if p.max_cpu_percent > 0.0 {
            format!("{:.0}", p.max_cpu_percent)
        } else {
            String::new()
        }
        .into(),
    );
    ui.set_sch_min_ram(
        if p.min_free_ram_mb > 0 {
            p.min_free_ram_mb.to_string()
        } else {
            String::new()
        }
        .into(),
    );
}

fn collect_generate_form(ui: &AppWindow) -> GenerateForm {
    GenerateForm {
        prompt: ui.get_prompt().to_string(),
        negative_prompt: ui.get_negative_prompt().to_string(),
        width: ui.get_width_text().to_string(),
        height: ui.get_height_text().to_string(),
        steps: ui.get_steps_text().to_string(),
        cfg: ui.get_cfg_text().to_string(),
        seed: ui.get_seed_text().to_string(),
        sampler: ui.get_sampler().to_string(),
        backend: ui.get_backend().to_string(),
        quiet: ui.get_quiet(),
        fit_desktop: ui.get_fit_desktop(),
        allow_upscale: ui.get_upscale(),
        loras: collect_lora_rows(&ui.get_gen_loras()),
    }
}

fn collect_settings_form(ui: &AppWindow) -> SettingsForm {
    let mut categories = Vec::new();
    let cats = ui.get_categories();
    for i in 0..cats.row_count() {
        if let Some(r) = cats.row_data(i) {
            if r.on {
                categories.push(r.key.to_string());
            }
        }
    }
    SettingsForm {
        theme: ui.get_theme().to_string(),
        prompt: ui.get_set_prompt().to_string(),
        negative: ui.get_set_negative().to_string(),
        width: ui.get_set_width().to_string(),
        height: ui.get_set_height().to_string(),
        steps: ui.get_set_steps().to_string(),
        cfg: ui.get_set_cfg().to_string(),
        seed: ui.get_set_seed().to_string(),
        backend: ui.get_set_backend().to_string(),
        device: ui.get_set_device().to_string(),
        threads: ui.get_set_threads().to_string(),
        cpu_cores: ui.get_set_cpu_cores().to_string(),
        vae: ui.get_set_vae().to_string(),
        sampler: ui.get_set_sampler().to_string(),
        scheduler: ui.get_set_scheduler().to_string(),
        fit: ui.get_set_fit().to_string(),
        monitor: ui.get_set_monitor().to_string(),
        rotation_enabled: ui.get_set_rotation_enabled(),
        rotation_interval: ui.get_set_rotation_interval().to_string(),
        apply_manual: ui.get_set_apply_manual(),
        apply_scheduled: ui.get_set_apply_scheduled(),
        quiet_mode: ui.get_set_quiet_mode(),
        quiet_threads: ui.get_set_quiet_threads().to_string(),
        quiet_low_prio: ui.get_set_quiet_low_prio(),
        quiet_mem: ui.get_set_quiet_mem().to_string(),
        quiet_gpu: ui.get_set_quiet_gpu().to_string(),
        away_minutes: ui.get_set_away_minutes().to_string(),
        idle_enabled: ui.get_set_idle_enabled(),
        idle_cpu: ui.get_set_idle_cpu().to_string(),
        idle_minutes: ui.get_set_idle_minutes().to_string(),
        idle_ram: ui.get_set_idle_ram().to_string(),
        pause_battery: ui.get_set_pause_battery(),
        notifications: ui.get_set_notifications(),
        close_tray: ui.get_set_close_tray(),
        low_priority: ui.get_set_low_priority(),
        hemisphere: ui.get_set_hemisphere().to_string(),
        season_override: ui.get_set_season_override().to_string(),
        categories,
        auto_fit_desktop: ui.get_set_auto_fit(),
        upscale_to_desktop: ui.get_set_upscale(),
        lock_generation_enabled: ui.get_set_lock_generation(),
        default_loras: collect_lora_rows(&ui.get_loras()),
    }
}

fn collect_schedule_form(ui: &AppWindow) -> ScheduleForm {
    let mut weekdays = Vec::new();
    if ui.get_sch_mon() {
        weekdays.push(1);
    }
    if ui.get_sch_tue() {
        weekdays.push(2);
    }
    if ui.get_sch_wed() {
        weekdays.push(3);
    }
    if ui.get_sch_thu() {
        weekdays.push(4);
    }
    if ui.get_sch_fri() {
        weekdays.push(5);
    }
    if ui.get_sch_sat() {
        weekdays.push(6);
    }
    if ui.get_sch_sun() {
        weekdays.push(7);
    }
    ScheduleForm {
        id: ui.get_editing_schedule_id().to_string(),
        name: ui.get_sch_name().to_string(),
        mode: ui.get_sch_mode().to_string(),
        prompt: ui.get_sch_prompt().to_string(),
        negative: ui.get_sch_negative().to_string(),
        time: ui.get_sch_time().to_string(),
        date: ui.get_sch_date().to_string(),
        interval: ui.get_sch_interval().to_string(),
        season: ui.get_sch_season().to_string(),
        width: ui.get_sch_width().to_string(),
        height: ui.get_sch_height().to_string(),
        steps: ui.get_sch_steps().to_string(),
        weekdays,
        quiet: ui.get_sch_quiet(),
        apply: ui.get_sch_apply(),
        enabled: ui.get_sch_enabled(),
        backend: ui.get_sch_backend().to_string(),
        model: ui.get_sch_model().to_string(),
        lora_default: ui.get_sch_lora_default(),
        loras: collect_lora_rows(&ui.get_sch_loras()),
        require_idle: ui.get_sch_require_idle(),
        min_idle: ui.get_sch_min_idle().to_string(),
        require_locked: ui.get_sch_require_locked(),
        max_cpu: ui.get_sch_max_cpu().to_string(),
        min_ram: ui.get_sch_min_ram().to_string(),
    }
}

// ===========================================================================
// Backend loop
// ===========================================================================

async fn backend_loop(
    ui: Weak<AppWindow>,
    tx: mpsc::UnboundedSender<Msg>,
    mut rx: mpsc::UnboundedReceiver<Msg>,
    close_to_tray: std::sync::Arc<std::sync::atomic::AtomicBool>,
) {
    let mut backend = Backend::new(ui, tx, close_to_tray);
    let mut ticker = tokio::time::interval(Duration::from_millis(1200));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    // First tick fires immediately; run initial connection attempt right away.
    loop {
        tokio::select! {
            _ = ticker.tick() => {
                backend.on_tick().await;
            }
            msg = rx.recv() => {
                match msg {
                    Some(m) => backend.handle(m).await,
                    None => break,
                }
            }
        }
    }
}

// ===========================================================================
// main
// ===========================================================================

/// Only one GUI instance per desktop session. A second launch asks the running
/// instance to show its window (tray "Open Wallpaper AI" / double-click) and
/// exits immediately.
fn claim_single_instance() -> bool {
    // SAFETY: named mutex; the handle is intentionally kept for process lifetime.
    unsafe {
        match CreateMutexW(None, false, w!("Local\\WallpaperAI.Gui")) {
            Ok(handle) => {
                if GetLastError() == ERROR_ALREADY_EXISTS {
                    let _ = OpenEventW(EVENT_MODIFY_STATE, false, w!("Local\\WallpaperAI.GuiShow"))
                        .map(|ev| {
                            let _ = SetEvent(ev);
                        });
                    false
                } else {
                    // HANDLE has no destructor; keeping the value alive is
                    // enough to hold the mutex for the process lifetime.
                    let _ = handle;
                    true
                }
            }
            Err(_) => true,
        }
    }
}

/// Listen for "show" / "quit" requests sent by the tray agent.
fn spawn_activation_listener(ui: Weak<AppWindow>) {
    // SAFETY: auto-reset events created for this session; kept open while the
    // GUI runs. The listener thread exits when the process does.
    unsafe {
        let Ok(show_ev) = CreateEventW(None, false, false, w!("Local\\WallpaperAI.GuiShow")) else {
            return;
        };
        let Ok(quit_ev) = CreateEventW(None, false, false, w!("Local\\WallpaperAI.GuiQuit")) else {
            return;
        };
        // HANDLE is a raw pointer and not `Send`; carry the values as integers.
        let show_raw = show_ev.0 as isize;
        let quit_raw = quit_ev.0 as isize;
        std::thread::Builder::new()
            .name("wallpaper-gui-activation".into())
            .spawn(move || {
                let handles = [
                    windows::Win32::Foundation::HANDLE(show_raw as *mut c_void),
                    windows::Win32::Foundation::HANDLE(quit_raw as *mut c_void),
                ];
                loop {
                    let r = WaitForMultipleObjects(&handles, false, u32::MAX);
                    if r == WAIT_OBJECT_0 {
                        let ui = ui.clone();
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(ui) = ui.upgrade() {
                                ui.show().ok();
                            }
                        });
                    } else if r.0 == WAIT_OBJECT_0.0 + 1 {
                        let _ = slint::invoke_from_event_loop(|| {
                            let _ = slint::quit_event_loop();
                        });
                        break;
                    } else {
                        break;
                    }
                }
            })
            .ok();
    }
}

fn main() {
    // `--autostart` / `--minimized` (registered for every user at sign-in):
    // start in the background without showing the window; a left click on the
    // tray icon (or launching the app again) shows it through GuiShow.
    let start_hidden = std::env::args().any(|a| a == "--autostart" || a == "--minimized" || a == "--hidden");
    if !claim_single_instance() {
        return;
    }

    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .try_init();

    let ui = match AppWindow::new() {
        Ok(ui) => ui,
        Err(e) => {
            eprintln!("Failed to create the Wallpaper AI window: {e}");
            std::process::exit(1);
        }
    };

    // Apply the Windows-following theme before the first frame is drawn.
    apply_theme(&ui, windows_apps_dark(), windows_accent_color());

    let (tx, rx) = mpsc::unbounded_channel::<Msg>();
    let close_to_tray = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    spawn_activation_listener(ui.as_weak());

    let rt = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("wallpaper-gui-backend")
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("Failed to start the GUI runtime: {e}");
            std::process::exit(1);
        }
    };

    // ---------------- UI callbacks (main thread) ----------------
    {
        let tx = tx.clone();
        let w = ui.as_weak();
        ui.on_generate(move || {
            let Some(ui) = w.upgrade() else { return };
            let _ = tx.send(Msg::Generate(collect_generate_form(&ui)));
        });
    }
    {
        let tx = tx.clone();
        let w = ui.as_weak();
        ui.on_regenerate(move || {
            let Some(ui) = w.upgrade() else { return };
            let _ = tx.send(Msg::Generate(collect_generate_form(&ui)));
        });
    }
    {
        let tx = tx.clone();
        ui.on_cancel_active(move || {
            let _ = tx.send(Msg::CancelActive);
        });
    }
    {
        let tx = tx.clone();
        ui.on_retry_job(move |id| {
            let _ = tx.send(Msg::RetryJob(id.to_string()));
        });
    }
    {
        let tx = tx.clone();
        ui.on_remove_job(move |id| {
            let _ = tx.send(Msg::RemoveJob(id.to_string()));
        });
    }
    {
        let tx = tx.clone();
        ui.on_apply_preview(move || {
            let _ = tx.send(Msg::ApplyPreview);
        });
    }
    {
        let tx = tx.clone();
        let w = ui.as_weak();
        ui.on_copy_prompt(move || {
            let Some(ui) = w.upgrade() else { return };
            let _ = tx.send(Msg::CopyPrompt(ui.get_prompt().to_string()));
        });
    }
    {
        let tx = tx.clone();
        ui.on_save_image(move || {
            let _ = tx.send(Msg::SaveImage);
        });
    }
    {
        let tx = tx.clone();
        ui.on_copy_image(move || {
            let _ = tx.send(Msg::CopyImage);
        });
    }
    {
        let tx = tx.clone();
        let w = ui.as_weak();
        ui.on_view_details(move || {
            let Some(ui) = w.upgrade() else { return };
            let text = format!(
                "{}\n{}\n\nPrompt:\n{}\n\nFile:\n{}",
                ui.get_preview_title(),
                ui.get_preview_meta(),
                ui.get_preview_prompt(),
                ui.get_preview_path()
            );
            let _ = tx.send(Msg::ViewDetails(text));
        });
    }
    {
        let tx = tx.clone();
        ui.on_open_images_folder(move || {
            let _ = tx.send(Msg::OpenFolder(FolderKind::Images));
        });
    }
    {
        let tx = tx.clone();
        ui.on_open_models_folder(move || {
            let _ = tx.send(Msg::OpenFolder(FolderKind::Models));
        });
    }
    {
        let tx = tx.clone();
        ui.on_select_history(move |id| {
            let _ = tx.send(Msg::SelectHistory(id.to_string()));
        });
    }
    {
        let tx = tx.clone();
        ui.on_apply_history(move |id| {
            let _ = tx.send(Msg::ApplyHistory(id.to_string()));
        });
    }
    {
        let tx = tx.clone();
        ui.on_delete_history(move |id| {
            let _ = tx.send(Msg::DeleteHistory(id.to_string()));
        });
    }
    {
        let tx = tx.clone();
        ui.on_search_history(move |text| {
            let _ = tx.send(Msg::SearchHistory(text.to_string()));
        });
    }
    {
        let tx = tx.clone();
        ui.on_new_schedule(move || {
            let _ = tx.send(Msg::NewSchedule);
        });
    }
    {
        let tx = tx.clone();
        let w = ui.as_weak();
        ui.on_save_schedule(move || {
            let Some(ui) = w.upgrade() else { return };
            let form = collect_schedule_form(&ui);
            let _ = tx.send(Msg::SaveSchedule(form));
        });
    }
    {
        let tx = tx.clone();
        ui.on_edit_schedule(move |id| {
            let _ = tx.send(Msg::EditSchedule(id.to_string()));
        });
    }
    {
        let tx = tx.clone();
        ui.on_run_schedule(move |id| {
            let _ = tx.send(Msg::RunSchedule(id.to_string()));
        });
    }
    {
        let tx = tx.clone();
        ui.on_delete_schedule(move |id| {
            let _ = tx.send(Msg::DeleteSchedule(id.to_string()));
        });
    }
    {
        let tx = tx.clone();
        ui.on_toggle_category(move |key| {
            let _ = tx.send(Msg::ToggleCategory(key.to_string()));
        });
    }
    {
        let tx = tx.clone();
        ui.on_toggle_pause(move || {
            let _ = tx.send(Msg::TogglePause);
        });
    }
    {
        let tx = tx.clone();
        ui.on_import_model(move || {
            let file = rfd::FileDialog::new()
                .set_title("Import an image generation model")
                .add_filter("Image models (*.gguf, *.safetensors, *.ckpt)", &["gguf", "safetensors", "ckpt", "bin"])
                .pick_file();
            if let Some(p) = file {
                let _ = tx.send(Msg::ImportModel(p.to_string_lossy().to_string()));
            }
        });
    }
    {
        let tx = tx.clone();
        ui.on_set_default_model(move |id| {
            let _ = tx.send(Msg::SetDefaultModel(id.to_string()));
        });
    }
    {
        let tx = tx.clone();
        ui.on_probe_model(move |id| {
            let _ = tx.send(Msg::ProbeModel(id.to_string()));
        });
    }
    {
        let tx = tx.clone();
        ui.on_remove_model(move |id| {
            let _ = tx.send(Msg::RemoveModel(id.to_string()));
        });
    }
    {
        let tx = tx.clone();
        let w = ui.as_weak();
        ui.on_save_settings(move || {
            let Some(ui) = w.upgrade() else { return };
            let form = collect_settings_form(&ui);
            let _ = tx.send(Msg::SaveSettings(form));
        });
    }
    {
        let tx = tx.clone();
        ui.on_reload_settings(move || {
            let _ = tx.send(Msg::ReloadSettings);
        });
    }
    {
        let tx = tx.clone();
        ui.on_refresh_all(move || {
            let _ = tx.send(Msg::RefreshAll);
        });
    }
    {
        let tx = tx.clone();
        ui.on_restart_worker(move || {
            let _ = tx.send(Msg::RestartWorker);
        });
    }
    {
        let tx = tx.clone();
        ui.on_restore_wallpaper(move || {
            let _ = tx.send(Msg::RestoreWallpaper);
        });
    }
    {
        let w = ui.as_weak();
        ui.on_match_desktop_size(move || {
            if let Some(ui) = w.upgrade() {
                let dw = ui.get_desktop_width_text();
                let dh = ui.get_desktop_height_text();
                if !dw.is_empty() && !dh.is_empty() {
                    ui.set_width_text(dw);
                    ui.set_height_text(dh);
                }
            }
        });
    }
    {
        let tx = tx.clone();
        ui.on_toggle_gen_lora(move |id| {
            let _ = tx.send(Msg::ToggleGenLora(id.to_string()));
        });
    }
    {
        let tx = tx.clone();
        ui.on_set_gen_lora_weight(move |id, weight| {
            let _ = tx.send(Msg::SetGenLoraWeight(id.to_string(), weight.to_string()));
        });
    }
    {
        let tx = tx.clone();
        ui.on_toggle_sch_lora(move |id| {
            let _ = tx.send(Msg::ToggleSchLora(id.to_string()));
        });
    }
    {
        let tx = tx.clone();
        ui.on_set_sch_lora_weight(move |id, weight| {
            let _ = tx.send(Msg::SetSchLoraWeight(id.to_string(), weight.to_string()));
        });
    }
    {
        let tx = tx.clone();
        ui.on_toggle_lora(move |id| {
            let _ = tx.send(Msg::ToggleLora(id.to_string()));
        });
    }
    {
        let tx = tx.clone();
        ui.on_set_lora_weight(move |id, weight| {
            let _ = tx.send(Msg::SetLoraWeight(id.to_string(), weight.to_string()));
        });
    }
    {
        let tx = tx.clone();
        ui.on_import_lora(move || {
            let file = rfd::FileDialog::new()
                .set_title("Import a LoRA adapter")
                .add_filter(
                    "LoRA adapters (*.safetensors, *.ckpt, *.pt, *.pth, *.gguf, *.bin)",
                    &["safetensors", "ckpt", "pt", "pth", "gguf", "bin"],
                )
                .pick_file();
            if let Some(p) = file {
                let _ = tx.send(Msg::ImportLora(p.to_string_lossy().to_string()));
            }
        });
    }
    {
        let tx = tx.clone();
        ui.on_remove_lora(move |id| {
            let _ = tx.send(Msg::RemoveLora(id.to_string()));
        });
    }
    {
        let tx = tx.clone();
        ui.on_open_loras_folder(move || {
            let _ = tx.send(Msg::OpenFolder(FolderKind::Loras));
        });
    }
    {
        ui.on_quit_app(move || {
            let _ = slint::quit_event_loop();
        });
    }
    {
        let w = ui.as_weak();
        ui.on_close_to_tray(move || {
            if let Some(ui) = w.upgrade() {
                let _ = ui.hide();
            }
        });
    }

    // Close button behaviour: hide to tray or quit, according to settings.
    {
        let close_flag = close_to_tray.clone();
        ui.window().on_close_requested(move || {
            if close_flag.load(std::sync::atomic::Ordering::Relaxed) {
                slint::CloseRequestResponse::HideWindow
            } else {
                let _ = slint::quit_event_loop();
                slint::CloseRequestResponse::HideWindow
            }
        });
    }

    // ---------------- start backend ----------------
    rt.spawn(backend_loop(ui.as_weak(), tx.clone(), rx, close_to_tray.clone()));

    // `run_event_loop_until_quit` (not `ui.run()`) keeps the process alive
    // when the last window is hidden, which is what close-to-tray needs. The
    // event loop still ends on `quit_event_loop()` (Quit button, tray Exit,
    // or the close button when `close_to_tray` is disabled).
    if !start_hidden {
        if let Err(e) = ui.show() {
            eprintln!("Wallpaper AI UI error: {e}");
            std::process::exit(1);
        }
    }
    let run_result = slint::run_event_loop_until_quit();
    rt.shutdown_background();
    if let Err(e) = run_result {
        eprintln!("Wallpaper AI UI error: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_lora(id: &str) -> LoraRecord {
        LoraRecord {
            id: id.into(),
            name: format!("lora-{id}"),
            file_name: format!("{id}.safetensors"),
            path: format!("C:\\loras\\{id}.safetensors"),
            size_bytes: 2048,
            status: "unverified".into(),
            message: String::new(),
            added_at: String::new(),
        }
    }

    #[test]
    fn lora_selection_toggle_and_weight_text_roundtrip() {
        let mut sel = lora_sel_from_refs(&[LoraRef::new("a", 0.75), LoraRef::new("b", 1.0)]);
        assert_eq!(sel.len(), 2);
        assert_eq!(sel[0], ("a".to_string(), "0.75".to_string()));
        toggle_lora_sel(&mut sel, "a");
        assert_eq!(sel.len(), 1);
        assert_eq!(sel[0].0, "b");
        toggle_lora_sel(&mut sel, "a");
        assert_eq!(sel.len(), 2);
        assert_eq!(sel[1], ("a".to_string(), "1.00".to_string()));
        set_lora_sel_weight(&mut sel, "a", "0.5");
        assert_eq!(sel[1], ("a".to_string(), "0.5".to_string()));
    }

    #[test]
    fn lora_rows_mark_attached_and_keep_weight_text() {
        let lib = vec![sample_lora("a"), sample_lora("b")];
        let rows = lora_rows(&lib, &[("b".to_string(), "0.70".to_string())]);
        assert_eq!(rows.len(), 2);
        assert!(!rows[0].active);
        assert_eq!(rows[0].weight.as_str(), "1.00");
        assert!(rows[1].active);
        assert_eq!(rows[1].weight.as_str(), "0.70");
        assert_eq!(rows[1].name.as_str(), "lora-b");
    }

    #[test]
    fn fmt_size_handles_bytes_kb_mb_and_gb() {
        assert_eq!(fmt_size(0), "0 B");
        assert_eq!(fmt_size(512), "512 B");
        assert_eq!(fmt_size(8192), "8 KB");
        assert_eq!(fmt_size(2 * 1024 * 1024), "2 MB");
        assert_eq!(fmt_size(2 * 1024 * 1024 * 1024), "2.00 GB");
    }

    #[test]
    fn generate_defaults_match_desktop_for_untouched_settings() {
        let mut s = Settings::default();
        assert_eq!((s.width, s.height), (512, 512));
        assert_eq!(
            gen_default_dims(&s, Some((1368, 768))),
            ("1368".to_string(), "768".to_string())
        );
        s.width = 768;
        s.height = 432;
        assert_eq!(
            gen_default_dims(&s, Some((1368, 768))),
            ("768".to_string(), "432".to_string())
        );
        assert_eq!(
            gen_default_dims(&Settings::default(), None),
            ("512".to_string(), "512".to_string())
        );
    }

    #[test]
    fn desktop_dims_round_to_generation_grid() {
        let monitors = vec![MonitorInfo {
            id: "m".into(),
            name: "Display".into(),
            width: 1366,
            height: 768,
            primary: true,
        }];
        assert_eq!(desktop_gen_dims(&monitors), Some((1368, 768)));
        let monitors = vec![MonitorInfo {
            id: "m".into(),
            name: "Display".into(),
            width: 1920,
            height: 1080,
            primary: true,
        }];
        assert_eq!(desktop_gen_dims(&monitors), Some((1920, 1080)));
    }

    #[test]
    fn manual_generation_carries_loras_and_desktop_fit() {
        let settings = Settings::default();
        let form = GenerateForm {
            prompt: "a lake".into(),
            negative_prompt: String::new(),
            width: "1368".into(),
            height: "768".into(),
            steps: "20".into(),
            cfg: "7.0".into(),
            seed: "-1".into(),
            sampler: "auto".into(),
            backend: "vulkan".into(),
            quiet: false,
            fit_desktop: true,
            allow_upscale: true,
            loras: vec![("l1".to_string(), "0.8".to_string())],
        };
        let p = build_generation_params(&form, &settings).expect("valid params");
        assert!(p.fit_to_desktop);
        assert!(p.allow_upscale);
        assert_eq!(p.loras.len(), 1);
        assert_eq!(p.loras[0].lora_id, "l1");
        assert_eq!(p.loras[0].weight, 0.8);
        assert_eq!(p.backend.as_deref(), Some("vulkan"));

        let bad = GenerateForm {
            loras: vec![("l1".to_string(), "9".to_string())],
            ..form
        };
        assert!(build_generation_params(&bad, &settings).is_err());
    }
}
