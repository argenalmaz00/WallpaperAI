//! Native Windows 11 toast notifications for quiet/background generation.
//!
//! Instead of drawing a custom window, the agent asks the Windows Shell
//! (`Windows.UI.Notifications`) for a real system toast. The live progress
//! toast shows the generation title, the prompt, a `<progress>` bar bound to
//! `NotificationData` (updated with `ToastNotifier.UpdateWithTagAndGroup`), and
//! a native **Cancel** button. When the job finishes, a separate completion
//! toast (`wai-done` tag) shows localized text, the generated image as a hero
//! preview and, when applicable, a **Set wallpaper** button (generated-only
//! jobs not yet applied to the desktop) and/or an **Undo apply** button that
//! restores the previous wallpaper.
//!
//! Both toasts carry the embedded app icon as a circular `appLogoOverride`.
//! Progress-toast strings are localized (`ToastLang::En` / `ToastLang::Ru`).
//!
//! Unpackaged desktop apps need an Application User Model ID (AUMID) that is
//! backed by a Start Menu shortcut carrying `System.AppUserModel.ID`, plus the
//! per-user `AppUserModelId` registration. Cancel/apply/open/undo actions use
//! protocol activation (`wallpaperai:cancel/<job-id>`,
//! `wallpaperai:apply/<job-id>`, `wallpaperai:open`, `wallpaperai:undo`); the
//! URI is delivered back to `WallpaperAIUserAgent.exe --toast-action <uri>`.
//!
//! Only quiet/background jobs are ever sent here by the service
//! (`Response::AgentActions.notification_job` / completion `Notify` actions);
//! ordinary foreground generation in the open GUI window shows no toast.

#![allow(dead_code)]

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use wallpaper_core::{Job, JobStatus};
use windows::core::{Interface, HSTRING, PCWSTR, PWSTR};
use windows::Data::Xml::Dom::XmlDocument;
use windows::Win32::Foundation::{ERROR_SUCCESS, PROPERTYKEY};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemAlloc, CoTaskMemFree, IPersistFile,
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READ,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_DWORD,
    REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::System::Variant::{VT_BSTR, VT_LPWSTR};
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_SINGLETHREADED};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{
    FOLDERID_CommonPrograms, FOLDERID_Programs, IShellLinkW, SHGetKnownFolderPath, ShellLink,
    KF_FLAG_DEFAULT,
};
use windows::UI::Notifications::{
    NotificationData, NotificationSetting, NotificationUpdateResult, ToastNotification,
    ToastNotificationManager, ToastNotifier,
};

/// Application User Model ID shared by the installer/agent registration.
pub const AUMID: &str = "WallpaperAI.Desktop";
/// URI scheme used by toast actions and toast body activation.
pub const SCHEME: &str = "wallpaperai";
/// Notification tag (max 16 characters) and group used to update/remove the
/// live progress toast.
pub const TAG: &str = "wai-progress";
/// Tag of the completion toast. Kept separate from [`TAG`] so the live
/// progress lifecycle (updates, cancel, hide on job end) never removes it.
pub const DONE_TAG: &str = "wai-done";
pub const GROUP: &str = "wallpaperai";
/// Minimum interval between live progress updates of the same toast.
const UPDATE_INTERVAL: Duration = Duration::from_millis(500);

/// Embedded app logo shown as the circular `appLogoOverride` of every toast.
const TOAST_ICON_PNG: &[u8] =
    include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/wallpaperai-64.png"));

const PKEY_APPUSERMODEL_ID: PROPERTYKEY = PROPERTYKEY {
    fmtid: windows::core::GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
    pid: 5,
};

/// Language used for the agent-owned progress toast strings. Completion toast
/// text is localized by the service; only the live progress toast is built
/// here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastLang {
    En,
    Ru,
}

impl ToastLang {
    /// Map a service language code (`"ru"` / `"en"`, case-insensitive) to a
    /// toast language; anything other than Russian falls back to English.
    pub fn from_code(code: &str) -> Self {
        if code.trim().eq_ignore_ascii_case("ru") {
            ToastLang::Ru
        } else {
            ToastLang::En
        }
    }

    /// Windows display language of the current user: Russian when the primary
    /// language id is `LANG_RUSSIAN` (0x19), English otherwise.
    pub fn system_default() -> Self {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetUserDefaultUILanguage() -> u16;
        }
        // SAFETY: plain Win32 query with no arguments; returns the LANGID.
        let lang_id = unsafe { GetUserDefaultUILanguage() };
        // The primary language id is the low 10 bits (LANG_RUSSIAN = 0x19).
        if (lang_id & 0x03ff) == 0x19 {
            ToastLang::Ru
        } else {
            ToastLang::En
        }
    }
}

/// Identity and registration parameters for a native toast sender.
#[derive(Clone, Debug)]
pub struct ToastConfig {
    pub aumid: String,
    pub scheme: String,
    pub display_name: String,
    pub app_folder: String,
    pub shortcut_name: String,
    pub shortcut_target: String,
    pub shortcut_icon: String,
    pub handler_command: String,
    pub tag: String,
    pub group: String,
    /// `file:///` URI of the app icon written to disk for `appLogoOverride`.
    /// Filled in by [`NativeToasts::new`]; `production` leaves it `None`.
    pub logo_uri: Option<String>,
}

impl ToastConfig {
    /// Production identity. The Start Menu shortcut points at `WallpaperAI.exe`
    /// next to the agent when present.
    pub fn production(agent_exe: &Path) -> Self {
        let exe = agent_exe.to_string_lossy().to_string();
        let dir = agent_exe.parent().unwrap_or_else(|| Path::new("."));
        let gui = dir.join("WallpaperAI.exe");
        let gui_s = if gui.is_file() {
            gui.to_string_lossy().to_string()
        } else {
            exe.clone()
        };
        Self {
            aumid: AUMID.into(),
            scheme: SCHEME.into(),
            display_name: "Wallpaper AI".into(),
            app_folder: "Wallpaper AI".into(),
            shortcut_name: "Wallpaper AI".into(),
            shortcut_target: gui_s.clone(),
            shortcut_icon: gui_s,
            handler_command: format!("\"{exe}\" --toast-action \"%1\""),
            tag: TAG.into(),
            group: GROUP.into(),
            logo_uri: None,
        }
    }

    pub fn open_uri(&self) -> String {
        format!("{}:open", self.scheme)
    }

    pub fn cancel_uri(&self, job_id: &str) -> String {
        format!("{}:cancel/{}", self.scheme, job_id)
    }

    pub fn apply_uri(&self, job_id: &str) -> String {
        format!("{}:apply/{}", self.scheme, job_id)
    }

    pub fn undo_uri(&self) -> String {
        format!("{}:undo", self.scheme)
    }
}

/// Job ids accepted in `wallpaperai:cancel/<id>` / `wallpaperai:apply/<id>`:
/// non-empty, at most 80 characters, ASCII alphanumerics plus `-` and `_`.
fn valid_job_id(job_id: &str) -> bool {
    !job_id.is_empty()
        && job_id.len() <= 80
        && job_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Action encoded in a toast activation URI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToastAction {
    Open,
    Cancel { job_id: String },
    Apply { job_id: String },
    Undo,
}

/// Parse `wallpaperai:open`, `wallpaperai:cancel/<job-id>`,
/// `wallpaperai:apply/<job-id>` or `wallpaperai:undo` for the production
/// scheme. Anything else (wrong scheme, malformed/unsafe job id) is rejected
/// and ignored by the protocol handler.
pub fn parse_action(uri: &str) -> Option<ToastAction> {
    parse_action_for_scheme(SCHEME, uri)
}

fn parse_action_for_scheme(scheme: &str, uri: &str) -> Option<ToastAction> {
    let (uri_scheme, rest) = uri.split_once(':')?;
    if !uri_scheme.eq_ignore_ascii_case(scheme) {
        return None;
    }
    let rest = rest.trim_start_matches('/');
    if rest.eq_ignore_ascii_case("open") {
        return Some(ToastAction::Open);
    }
    if rest.eq_ignore_ascii_case("undo") {
        return Some(ToastAction::Undo);
    }
    let (verb, job_id) = rest.split_once('/')?;
    if !valid_job_id(job_id) {
        return None;
    }
    if verb.eq_ignore_ascii_case("cancel") {
        Some(ToastAction::Cancel {
            job_id: job_id.to_string(),
        })
    } else if verb.eq_ignore_ascii_case("apply") {
        Some(ToastAction::Apply {
            job_id: job_id.to_string(),
        })
    } else {
        None
    }
}

/// View model for the progress toast of one synthetic/service job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToastView {
    pub title: String,
    pub prompt: String,
    pub progress_title: String,
    pub status: String,
    pub value: String,
    pub stage: String,
    pub job_id: String,
}

impl ToastView {
    pub fn from_job(job: &Job, lang: ToastLang) -> Self {
        let title = match (job.params.quiet, lang) {
            (true, ToastLang::En) => "Quiet generation",
            (true, ToastLang::Ru) => "Тихая генерация",
            (false, ToastLang::En) => "Background generation",
            (false, ToastLang::Ru) => "Фоновая генерация",
        };
        let progress_title = match lang {
            ToastLang::En => "Generating wallpaper",
            ToastLang::Ru => "Генерация обоев",
        };
        Self {
            title: title.into(),
            prompt: clean_prompt(&job.params.prompt, lang),
            progress_title: progress_title.into(),
            status: format_status(job, lang),
            value: progress_value(job),
            stage: job.stage.clone(),
            job_id: job.id.clone(),
        }
    }
}

fn stage_label(stage: &str) -> String {
    let mut chars = stage.replace('_', " ").chars().collect::<Vec<_>>();
    if let Some(first) = chars.first_mut() {
        *first = first.to_ascii_uppercase();
    }
    chars.into_iter().collect()
}

/// Russian label for common engine stage ids; unknown stages fall back to
/// [`stage_label`].
fn stage_label_ru(stage: &str) -> String {
    match stage {
        "preparing" => "Подготовка".into(),
        "executing" => "Выполнение".into(),
        "tiling" => "Тайлинг".into(),
        "decode" | "vae_decode" => "Декодирование".into(),
        "compiling" => "Компиляция".into(),
        "saving" => "Сохранение".into(),
        other => stage_label(other),
    }
}

/// Human-readable status line inside the progress toast.
fn format_status(job: &Job, lang: ToastLang) -> String {
    let elapsed = fmt_elapsed(job.elapsed_ms, lang);
    if job.stage == "cancelling" {
        return match lang {
            ToastLang::En => "Cancelling...".into(),
            ToastLang::Ru => "Отмена…".into(),
        };
    }
    match job.status {
        JobStatus::Queued => match lang {
            ToastLang::En => "Waiting in queue".into(),
            ToastLang::Ru => "В очереди".into(),
        },
        JobStatus::Running => match job.stage.as_str() {
            "starting" => match lang {
                ToastLang::En => format!("Starting inference worker - {elapsed}"),
                ToastLang::Ru => format!("Запуск worker — {elapsed}"),
            },
            "loading" => match lang {
                ToastLang::En => format!("Loading model - {elapsed}"),
                ToastLang::Ru => format!("Загрузка модели — {elapsed}"),
            },
            "sampling" | "" => {
                if job.progress_total > 0 {
                    let pct = (progress_fraction(job).unwrap_or(0.0) * 100.0).round() as u32;
                    match lang {
                        ToastLang::En => format!(
                            "Generating image - step {}/{} ({}%) - {}",
                            job.progress_step, job.progress_total, pct, elapsed
                        ),
                        ToastLang::Ru => format!(
                            "Генерация изображения — шаг {}/{} ({}%) — {}",
                            job.progress_step, job.progress_total, pct, elapsed
                        ),
                    }
                } else {
                    match lang {
                        ToastLang::En => format!("Generating image - {elapsed}"),
                        ToastLang::Ru => format!("Генерация изображения — {elapsed}"),
                    }
                }
            }
            other => match lang {
                ToastLang::En => format!("{} - {}", stage_label(other), elapsed),
                ToastLang::Ru => format!("{} — {}", stage_label_ru(other), elapsed),
            },
        },
        JobStatus::Completed => match lang {
            ToastLang::En => "Completed".into(),
            ToastLang::Ru => "Готово".into(),
        },
        JobStatus::Failed => job.error.clone().unwrap_or_else(|| {
            match lang {
                ToastLang::En => "Generation failed".into(),
                ToastLang::Ru => "Ошибка генерации".into(),
            }
        }),
        JobStatus::Cancelled => match lang {
            ToastLang::En => "Cancelled".into(),
            ToastLang::Ru => "Отменено".into(),
        },
        JobStatus::Interrupted => job.error.clone().unwrap_or_else(|| {
            match lang {
                ToastLang::En => "Interrupted".into(),
                ToastLang::Ru => "Прервано".into(),
            }
        }),
    }
}

fn fmt_elapsed(ms: u64, lang: ToastLang) -> String {
    if ms < 60_000 {
        match lang {
            ToastLang::En => format!("{:.1} s", ms as f64 / 1000.0),
            ToastLang::Ru => format!("{:.1} с", ms as f64 / 1000.0).replace('.', ","),
        }
    } else {
        let secs = ms / 1000;
        match lang {
            ToastLang::En => format!("{}m {:02}s", secs / 60, secs % 60),
            ToastLang::Ru => format!("{} мин {:02} с", secs / 60, secs % 60),
        }
    }
}

/// Determinate progress (0..=1) once the sampler reports steps; `None` means
/// an indeterminate phase (queued, loading, starting, cancelling).
fn progress_fraction(job: &Job) -> Option<f32> {
    if job.status != JobStatus::Running || job.stage == "cancelling" {
        return None;
    }
    if job.progress_total > 0 {
        Some((job.progress_step as f32 / job.progress_total as f32).clamp(0.0, 1.0))
    } else {
        None
    }
}

/// `NotificationData` value for the `<progress value="{progressValue}">`
/// binding: a number formatted with invariant decimal separator, or the
/// literal `indeterminate` for unknown phases.
fn progress_value(job: &Job) -> String {
    match progress_fraction(job) {
        Some(f) => format!("{:.3}", f),
        None => "indeterminate".into(),
    }
}

/// Collapse whitespace/control characters and keep the prompt to a length
/// that renders well in a toast.
fn clean_prompt(prompt: &str, lang: ToastLang) -> String {
    let mut out = String::new();
    let mut last_space = false;
    for ch in prompt.chars() {
        if ch.is_control() || ch.is_whitespace() {
            if !last_space && !out.is_empty() {
                out.push(' ');
                last_space = true;
            }
        } else {
            out.push(ch);
            last_space = false;
        }
    }
    let trimmed = out.trim();
    if trimmed.is_empty() {
        return match lang {
            ToastLang::En => "Wallpaper generation".into(),
            ToastLang::Ru => "Генерация обоев".into(),
        };
    }
    truncate_chars(trimmed, 200)
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Optional circular app-logo `<image placement="appLogoOverride">` element
/// for insertion inside `<binding template="ToastGeneric">` before the texts.
fn logo_xml(config: &ToastConfig) -> String {
    match &config.logo_uri {
        Some(uri) => format!(
            "\n      <image placement=\"appLogoOverride\" hint-crop=\"circle\" src=\"{}\" alt=\"Wallpaper AI\" />",
            escape_xml(uri),
        ),
        None => String::new(),
    }
}

/// ToastGeneric XML with a native progress bar. `progressValue` and
/// `progressStatus` are data-bound placeholders supplied through
/// `NotificationData` on `Show` and every `UpdateWithTagAndGroup`. `lang`
/// selects the localized Cancel button label; the view strings are already
/// localized.
pub fn build_progress_xml(config: &ToastConfig, view: &ToastView, lang: ToastLang) -> String {
    let cancel_label = match lang {
        ToastLang::En => "Cancel",
        ToastLang::Ru => "Отмена",
    };
    format!(
        r#"<toast activationType="protocol" launch="{launch}">
  <visual>
    <binding template="ToastGeneric">{logo}
      <text>{title}</text>
      <text>{prompt}</text>
      <progress title="{ptitle}" value="{{progressValue}}" status="{{progressStatus}}" />
    </binding>
  </visual>
  <actions>
    <action content="{cancel_label}" arguments="{cancel}" activationType="protocol" />
  </actions>
  <audio silent="true" />
</toast>"#,
        launch = escape_xml(&config.open_uri()),
        logo = logo_xml(config),
        title = escape_xml(&view.title),
        prompt = escape_xml(&view.prompt),
        ptitle = escape_xml(&view.progress_title),
        cancel_label = escape_xml(cancel_label),
        cancel = escape_xml(&config.cancel_uri(&view.job_id)),
    )
}

/// `true` for bytes kept verbatim in a URI path (RFC 3986 unreserved plus the
/// `/` separator and the drive `:` of a Windows path). Everything else is
/// UTF-8 percent-encoded with uppercase hex digits.
fn uri_path_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~' | b'/' | b':')
}

/// Build a `file:///` URI for an absolute local path (RFC 8089). Verbatim
/// prefixes (`\\?\`, `\\?\UNC\`) are stripped, backslashes become forward
/// slashes and spaces, non-ASCII characters, `#`, `%`, `&`, ... are
/// percent-encoded. Relative paths are rejected (`None`).
pub fn file_uri_from_path(path: &Path) -> Option<String> {
    let raw = path.to_str()?.trim();
    if raw.is_empty() {
        return None;
    }
    let stripped = if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        raw.to_string()
    };
    let slashed = stripped.replace('\\', "/");
    let (prefix, rest) = if let Some(unc) = slashed.strip_prefix("//") {
        ("file://", unc)
    } else if let Some(abs) = slashed.strip_prefix('/') {
        ("file:///", abs)
    } else {
        let bytes = slashed.as_bytes();
        if bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && bytes[2] == b'/'
        {
            ("file:///", slashed.as_str())
        } else {
            return None;
        }
    };
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(prefix.len() + rest.len() + 16);
    out.push_str(prefix);
    for &b in rest.as_bytes() {
        if uri_path_char(b) {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        }
    }
    Some(out)
}

/// Per-user path of the toast app icon: `%LOCALAPPDATA%\WallpaperAI\toast-icon.png`
/// (system temp directory when `LOCALAPPDATA` is unavailable).
fn toast_icon_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(std::env::temp_dir);
    base.join("WallpaperAI").join("toast-icon.png")
}

/// Write `bytes` to `path` (creating parent directories) unless the file
/// already holds identical content. Returns `true` when `path` contains
/// `bytes` afterwards.
fn ensure_logo_file(path: &Path, bytes: &[u8]) -> bool {
    if let Ok(existing) = std::fs::read(path) {
        if existing == bytes {
            return true;
        }
    }
    if let Some(parent) = path.parent() {
        if let Err(e) = std::fs::create_dir_all(parent) {
            tracing::warn!(
                "Could not create toast icon directory {}: {e}",
                parent.display()
            );
            return false;
        }
    }
    match std::fs::write(path, bytes) {
        Ok(()) => true,
        Err(e) => {
            tracing::warn!("Could not write toast icon {}: {e}", path.display());
            false
        }
    }
}

/// Materialize the embedded app icon for `appLogoOverride` and return its
/// `file:///` URI, or `None` when the file cannot be written.
fn ensure_toast_logo_uri() -> Option<String> {
    let path = toast_icon_path();
    if !ensure_logo_file(&path, TOAST_ICON_PNG) {
        return None;
    }
    file_uri_from_path(&path)
}

/// Resolve the generated image path to a `file:///` preview URI. Returns
/// `None` when the path is empty/missing, has a non-image extension or cannot
/// be represented as an absolute file URI, so the toast is shown without a
/// broken image.
pub fn preview_image_uri(image_path: Option<&str>) -> Option<String> {
    let raw = image_path?.trim();
    if raw.is_empty() {
        return None;
    }
    let path = Path::new(raw);
    if !path.is_file() {
        return None;
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());
    if !matches!(
        ext.as_deref(),
        Some("png" | "jpg" | "jpeg" | "bmp" | "gif" | "webp")
    ) {
        return None;
    }
    file_uri_from_path(path)
}

/// View model for the completion toast. The service localizes `title`,
/// `body`, `undo_label` and `apply_label`; the preview image path is converted
/// to a local `file:///` URI here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompletionToastView {
    pub title: String,
    pub body: String,
    pub image_uri: Option<String>,
    /// Label of the undo button; `None` hides the button.
    pub undo_label: Option<String>,
    /// Label of the "set wallpaper" button; needs a valid `apply_job_id`.
    pub apply_label: Option<String>,
    /// Job whose generated image is applied by the "set wallpaper" button.
    pub apply_job_id: Option<String>,
}

impl CompletionToastView {
    pub fn new(
        title: &str,
        body: &str,
        image_path: Option<&str>,
        undo_label: Option<&str>,
        apply_label: Option<&str>,
        apply_job_id: Option<&str>,
    ) -> Self {
        let image_uri = preview_image_uri(image_path);
        if image_uri.is_none() && image_path.is_some_and(|p| !p.trim().is_empty()) {
            tracing::debug!(
                "Completion toast preview image is missing or unsupported: {:?}",
                image_path
            );
        }
        let undo_label = undo_label
            .map(str::trim)
            .filter(|label| !label.is_empty())
            .map(str::to_string);
        let apply_label = apply_label
            .map(str::trim)
            .filter(|label| !label.is_empty())
            .map(str::to_string);
        let apply_job_id = apply_job_id
            .map(str::trim)
            .filter(|id| valid_job_id(id))
            .map(str::to_string);
        Self {
            title: title.trim().to_string(),
            body: body.trim().to_string(),
            image_uri,
            undo_label,
            apply_label,
            apply_job_id,
        }
    }
}

/// ToastGeneric XML for a completion notification: localized title/body, an
/// optional app-logo override, an optional hero preview image and optional
/// action buttons ("set wallpaper" then "undo apply"). No progress binding is
/// used, so the toast is static and lives under [`DONE_TAG`].
pub fn build_completion_xml(config: &ToastConfig, view: &CompletionToastView) -> String {
    let image = match &view.image_uri {
        Some(uri) => format!(
            "\n      <image placement=\"hero\" src=\"{}\" alt=\"{}\" />",
            escape_xml(uri),
            escape_xml(&view.title),
        ),
        None => String::new(),
    };
    let mut action_lines: Vec<String> = Vec::new();
    if let (Some(label), Some(job_id)) = (&view.apply_label, &view.apply_job_id) {
        let label = label.trim();
        let job_id = job_id.trim();
        if !label.is_empty() && valid_job_id(job_id) {
            action_lines.push(format!(
                "\n    <action content=\"{}\" arguments=\"{}\" activationType=\"protocol\" />",
                escape_xml(label),
                escape_xml(&config.apply_uri(job_id)),
            ));
        }
    }
    if let Some(label) = view
        .undo_label
        .as_deref()
        .map(str::trim)
        .filter(|label| !label.is_empty())
    {
        action_lines.push(format!(
            "\n    <action content=\"{}\" arguments=\"{}\" activationType=\"protocol\" />",
            escape_xml(label),
            escape_xml(&config.undo_uri()),
        ));
    }
    let actions = if action_lines.is_empty() {
        String::new()
    } else {
        format!("\n  <actions>{}\n  </actions>", action_lines.concat())
    };
    format!(
        r#"<toast activationType="protocol" launch="{launch}">
  <visual>
    <binding template="ToastGeneric">{logo}
      <text>{title}</text>
      <text>{body}</text>{image}
    </binding>
  </visual>{actions}
</toast>"#,
        launch = escape_xml(&config.open_uri()),
        logo = logo_xml(config),
        title = escape_xml(&view.title),
        body = escape_xml(&view.body),
    )
}

fn progress_notification_data(view: &ToastView, seq: u32) -> Result<NotificationData, String> {
    let data = NotificationData::new().map_err(|e| e.to_string())?;
    let values = data.Values().map_err(|e| e.to_string())?;
    values
        .Insert(
            &HSTRING::from("progressValue"),
            &HSTRING::from(view.value.as_str()),
        )
        .map_err(|e| e.to_string())?;
    values
        .Insert(
            &HSTRING::from("progressStatus"),
            &HSTRING::from(view.status.as_str()),
        )
        .map_err(|e| e.to_string())?;
    data.SetSequenceNumber(seq).map_err(|e| e.to_string())?;
    Ok(data)
}

#[derive(Default)]
struct ToastState {
    job_id: Option<String>,
    sent_status: String,
    sent_value: String,
    shown: bool,
    lost: bool,
    disabled: bool,
    error_logged: bool,
}

/// Owns WinRT toast objects and the live progress toast of the agent.
/// Must be created, synced and dropped on the agent's UI thread.
pub struct NativeToasts {
    config: ToastConfig,
    notifier: Option<ToastNotifier>,
    active_toast: Option<ToastNotification>,
    lang: ToastLang,
    state: ToastState,
    seq: u32,
    last_update: Option<Instant>,
    disabled_logged: bool,
}

impl NativeToasts {
    pub fn new(mut config: ToastConfig) -> Self {
        // Materialize the embedded app icon once for the appLogoOverride of
        // both progress and completion toasts.
        config.logo_uri = ensure_toast_logo_uri();
        // SAFETY: called on the agent UI thread; failing COM init is handled
        // by the toast calls themselves (they report an error instead).
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let _ = RoInitialize(RO_INIT_SINGLETHREADED);
        }
        if let Err(e) = register_identity(&config, None) {
            tracing::warn!("Windows toast registration failed: {e}");
        }
        let notifier = match ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(
            config.aumid.as_str(),
        )) {
            Ok(n) => Some(n),
            Err(e) => {
                tracing::warn!("Could not create the Windows toast notifier: {e}");
                None
            }
        };
        tracing::info!(
            "Native Windows toast notifications ready (AUMID '{}', scheme '{}')",
            config.aumid,
            config.scheme
        );
        Self {
            config,
            notifier,
            active_toast: None,
            lang: ToastLang::system_default(),
            state: ToastState::default(),
            seq: 0,
            last_update: None,
            disabled_logged: false,
        }
    }

    /// Select the language of the agent-owned progress toast strings. If the
    /// language changes, the next `sync` rebuilds the live toast so its static
    /// XML (title, progress title, Cancel label) is re-rendered too.
    pub fn set_language(&mut self, lang: ToastLang) {
        if self.lang == lang {
            return;
        }
        self.lang = lang;
        self.state = ToastState::default();
        self.last_update = None;
    }

    /// Show/update the progress toast for `job`, or remove it when `None`
    /// (job finished, notifications disabled, service unreachable, exit).
    pub fn sync(&mut self, job: Option<&Job>) {
        let Some(job) = job else {
            self.hide();
            return;
        };
        let view = ToastView::from_job(job, self.lang);
        let new_job = self.state.job_id.as_deref() != Some(job.id.as_str());
        if new_job {
            if self.state.job_id.is_some() {
                self.remove_toast();
            }
            self.state = ToastState {
                job_id: Some(job.id.clone()),
                ..ToastState::default()
            };
            self.show_progress(&view);
            return;
        }
        if self.state.disabled || self.state.lost || !self.state.shown {
            return;
        }
        let changed = self.state.sent_status != view.status || self.state.sent_value != view.value;
        if !changed {
            return;
        }
        if let Some(last) = self.last_update {
            if last.elapsed() < UPDATE_INTERVAL {
                return;
            }
        }
        self.update_progress(&view);
    }

    /// Remove any active progress toast and reset state.
    pub fn hide(&mut self) {
        if self.state.job_id.is_none() && self.active_toast.is_none() {
            return;
        }
        self.remove_toast();
        self.state = ToastState::default();
        self.last_update = None;
    }

    /// Show a completion toast (localized text, optional preview image and
    /// optional undo button) under its own [`DONE_TAG`], replacing any previous
    /// completion toast. Returns an error when native toasts are unavailable,
    /// disabled by Windows settings or fail so the caller can fall back to the
    /// legacy tray balloon. The live progress toast state is left untouched.
    pub fn show_completion(&mut self, view: &CompletionToastView) -> Result<(), String> {
        if self.notifier.is_none() {
            return Err("Windows toast notifier is unavailable".into());
        }
        let notifier = self.notifier.as_ref().expect("checked above");
        match notifier.Setting() {
            Ok(setting) if setting == NotificationSetting::Enabled => {}
            Ok(setting) => {
                return Err(format!(
                    "Windows toast notifications are disabled in system settings ({setting:?})"
                ));
            }
            Err(e) => tracing::debug!("Could not query Windows toast setting: {e}"),
        }
        self.remove_completion_toast();
        let xml = build_completion_xml(&self.config, view);
        let doc = XmlDocument::new().map_err(|e| format!("create toast XML document: {e}"))?;
        doc.LoadXml(&HSTRING::from(xml.as_str()))
            .map_err(|e| format!("load toast XML: {e}"))?;
        let toast = ToastNotification::CreateToastNotification(&doc)
            .map_err(|e| format!("create toast notification: {e}"))?;
        toast
            .SetTag(&HSTRING::from(DONE_TAG))
            .map_err(|e| format!("set toast tag: {e}"))?;
        toast
            .SetGroup(&HSTRING::from(self.config.group.as_str()))
            .map_err(|e| format!("set toast group: {e}"))?;
        notifier
            .Show(&toast)
            .map_err(|e| format!("show toast: {e}"))?;
        tracing::info!(
            "Showing Windows completion toast '{}' (preview={}, apply={}, undo={})",
            view.title,
            view.image_uri.is_some(),
            view.apply_label.is_some() && view.apply_job_id.is_some(),
            view.undo_label.is_some()
        );
        Ok(())
    }

    /// Remove the previous completion toast from Action Center, if any.
    fn remove_completion_toast(&self) {
        let tag = HSTRING::from(DONE_TAG);
        let group = HSTRING::from(self.config.group.as_str());
        let aumid = HSTRING::from(self.config.aumid.as_str());
        let result = ToastNotificationManager::History()
            .and_then(|h| h.RemoveGroupedTagWithId(&tag, &group, &aumid));
        match result {
            Ok(()) => tracing::debug!("Removed previous Windows completion toast"),
            Err(e) => tracing::debug!("Could not remove previous completion toast: {e}"),
        }
    }

    fn show_progress(&mut self, view: &ToastView) -> bool {
        let Some(notifier) = &self.notifier else {
            return false;
        };
        match notifier.Setting() {
            Ok(setting) if setting == NotificationSetting::Enabled => {}
            Ok(setting) => {
                self.state.disabled = true;
                if !self.disabled_logged {
                    tracing::info!(
                        "Windows toast notifications are turned off by system settings ({setting:?}); skipping progress toast"
                    );
                    self.disabled_logged = true;
                }
                return false;
            }
            Err(e) => {
                tracing::debug!("Could not query Windows toast setting: {e}");
            }
        }
        self.seq = self.seq.wrapping_add(1);
        if self.seq == 0 {
            self.seq = 1;
        }
        let xml = build_progress_xml(&self.config, view, self.lang);
        let doc = match XmlDocument::new() {
            Ok(d) => d,
            Err(e) => {
                tracing::warn!("Could not create toast XML document: {e}");
                return false;
            }
        };
        if let Err(e) = doc.LoadXml(&HSTRING::from(xml.as_str())) {
            tracing::warn!("Could not load toast XML: {e}");
            return false;
        }
        let toast = match ToastNotification::CreateToastNotification(&doc) {
            Ok(t) => t,
            Err(e) => {
                tracing::warn!("Could not create Windows toast notification: {e}");
                return false;
            }
        };
        let tag = HSTRING::from(self.config.tag.as_str());
        let group = HSTRING::from(self.config.group.as_str());
        if let Err(e) = toast.SetTag(&tag) {
            tracing::warn!("Could not set toast tag: {e}");
            return false;
        }
        if let Err(e) = toast.SetGroup(&group) {
            tracing::warn!("Could not set toast group: {e}");
            return false;
        }
        let data = match progress_notification_data(view, self.seq) {
            Ok(d) => d,
            Err(e) => {
                tracing::warn!("Could not build toast progress data: {e}");
                return false;
            }
        };
        if let Err(e) = toast.SetData(&data) {
            tracing::warn!("Could not bind toast progress data: {e}");
            return false;
        }
        if let Err(e) = notifier.Show(&toast) {
            tracing::warn!("Windows toast Show failed: {e}");
            return false;
        }
        tracing::info!(
            "Showing Windows toast notification for job {} ({})",
            view.job_id,
            view.title
        );
        tracing::debug!(
            "Toast initial data (job {}): value={} status={:?}",
            view.job_id,
            view.value,
            view.status
        );
        self.active_toast = Some(toast);
        self.state.shown = true;
        self.state.lost = false;
        self.state.disabled = false;
        self.state.error_logged = false;
        self.state.sent_status = view.status.clone();
        self.state.sent_value = view.value.clone();
        self.last_update = Some(Instant::now());
        true
    }

    fn update_progress(&mut self, view: &ToastView) {
        let Some(notifier) = &self.notifier else {
            return;
        };
        self.seq = self.seq.wrapping_add(1);
        if self.seq == 0 {
            self.seq = 1;
        }
        let data = match progress_notification_data(view, self.seq) {
            Ok(d) => d,
            Err(e) => {
                self.log_update_error(&format!("could not build toast update data: {e}"));
                self.last_update = Some(Instant::now());
                return;
            }
        };
        let tag = HSTRING::from(self.config.tag.as_str());
        let group = HSTRING::from(self.config.group.as_str());
        match notifier.UpdateWithTagAndGroup(&data, &tag, &group) {
            Ok(result) if result == NotificationUpdateResult::Succeeded => {
                self.state.sent_status = view.status.clone();
                self.state.sent_value = view.value.clone();
                self.state.error_logged = false;
                self.last_update = Some(Instant::now());
                tracing::debug!(
                    "Toast progress updated (job {}): value={} status={:?}",
                    view.job_id,
                    view.value,
                    view.status
                );
            }
            Ok(result) if result == NotificationUpdateResult::NotificationNotFound => {
                self.state.lost = true;
                self.last_update = Some(Instant::now());
                tracing::info!(
                    "Windows toast notification for job {} was dismissed; it will not be re-shown for the same job",
                    view.job_id
                );
            }
            Ok(result) => {
                self.log_update_error(&format!("UpdateWithTagAndGroup returned {result:?}"));
                self.last_update = Some(Instant::now());
            }
            Err(e) => {
                self.log_update_error(&format!("UpdateWithTagAndGroup failed: {e}"));
                self.last_update = Some(Instant::now());
            }
        }
    }

    fn log_update_error(&mut self, message: &str) {
        if self.state.error_logged {
            tracing::debug!("Windows toast progress update failed: {message}");
        } else {
            self.state.error_logged = true;
            tracing::warn!("Windows toast progress update failed: {message}");
        }
    }

    fn remove_toast(&mut self) {
        if let Some(notifier) = &self.notifier {
            if let Some(toast) = &self.active_toast {
                let _ = notifier.Hide(toast);
            }
            let tag = HSTRING::from(self.config.tag.as_str());
            let group = HSTRING::from(self.config.group.as_str());
            let aumid = HSTRING::from(self.config.aumid.as_str());
            let result = ToastNotificationManager::History()
                .and_then(|h| h.RemoveGroupedTagWithId(&tag, &group, &aumid));
            match result {
                Ok(()) => tracing::info!("Windows toast notification removed"),
                Err(e) => tracing::debug!("Could not remove Windows toast notification: {e}"),
            }
        }
        self.active_toast = None;
        self.state.shown = false;
    }
}

impl Drop for NativeToasts {
    fn drop(&mut self) {
        self.hide();
    }
}

/// Register AUMID/protocol in HKCU and make sure a Start Menu shortcut with
/// `System.AppUserModel.ID` exists. An explicit `shortcut` path (used by the
/// installers to stamp the shared Start Menu shortcut) is written directly.
pub fn register_identity(config: &ToastConfig, shortcut: Option<&Path>) -> Result<(), String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    register_registry(config)?;
    match shortcut {
        Some(path) => write_shortcut(path, config)?,
        None => {
            ensure_shortcut(config)?;
        }
    }
    Ok(())
}

/// CLI entry for `WallpaperAIUserAgent.exe --register-toast [<shortcut.lnk>]`.
/// Registers the resolver for the current user and creates (or stamps) the
/// Start Menu shortcut; never contacts the service or starts generation.
pub fn register_current(shortcut: Option<&Path>) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    let config = ToastConfig::production(&exe);
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    register_identity(&config, shortcut)?;
    tracing::info!(
        "Registered Windows toast identity '{}' for {}",
        config.aumid,
        exe.display()
    );
    Ok(())
}

fn register_registry(config: &ToastConfig) -> Result<(), String> {
    // Per-user application identity (display name/icon shown by the Shell).
    let app_key = format!("Software\\Classes\\AppUserModelId\\{}", config.aumid);
    reg_set_string(&app_key, "DisplayName", &config.display_name)?;
    reg_set_string(&app_key, "IconUri", &config.shortcut_icon)?;
    reg_set_dword(&app_key, "ShowInSettings", 1)?;

    // Protocol activation: wallpaperai:open / wallpaperai:cancel/<job>.
    let scheme_key = format!("Software\\Classes\\{}", config.scheme);
    reg_set_string(&scheme_key, "", &format!("URL:{}", config.display_name))?;
    reg_set_string(&scheme_key, "URL Protocol", "")?;
    reg_set_string(
        &format!("{scheme_key}\\shell\\open\\command"),
        "",
        &config.handler_command,
    )?;
    Ok(())
}

fn ensure_shortcut(config: &ToastConfig) -> Result<Option<PathBuf>, String> {
    let common = known_folder_path(&FOLDERID_CommonPrograms).map(|base| {
        base.join(&config.app_folder)
            .join(format!("{}.lnk", config.shortcut_name))
    });
    if let Some(path) = &common {
        if shortcut_has_aumid(path, &config.aumid) {
            return Ok(Some(path.clone()));
        }
    }
    let user = known_folder_path(&FOLDERID_Programs)
        .ok_or_else(|| "could not resolve the per-user Start Menu folder".to_string())?
        .join(&config.app_folder)
        .join(format!("{}.lnk", config.shortcut_name));
    if shortcut_has_aumid(&user, &config.aumid) {
        return Ok(Some(user));
    }
    write_shortcut(&user, config)?;
    tracing::info!(
        "Created Start Menu shortcut for toast identity: {}",
        user.display()
    );
    Ok(Some(user))
}

fn known_folder_path(id: &windows::core::GUID) -> Option<PathBuf> {
    // SAFETY: valid known-folder id; returned string is freed with CoTaskMemFree.
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        if p.is_null() {
            return None;
        }
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const c_void));
        s.map(PathBuf::from)
    }
}

fn write_shortcut(lnk: &Path, config: &ToastConfig) -> Result<(), String> {
    // SAFETY: all COM objects/strings live for the duration of each call.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| format!("CoCreateInstance(ShellLink): {e}"))?;
        let wt = wide(&config.shortcut_target);
        link.SetPath(PCWSTR(wt.as_ptr()))
            .map_err(|e| format!("IShellLink::SetPath: {e}"))?;
        if let Some(dir) = Path::new(&config.shortcut_target).parent() {
            let wd = wide(&dir.to_string_lossy());
            let _ = link.SetWorkingDirectory(PCWSTR(wd.as_ptr()));
        }
        let wi = wide(&config.shortcut_icon);
        let _ = link.SetIconLocation(PCWSTR(wi.as_ptr()), 0);
        let wdesc = wide(&config.display_name);
        let _ = link.SetDescription(PCWSTR(wdesc.as_ptr()));

        let pv = propvariant_lpwstr(&config.aumid);
        let store: IPropertyStore = link
            .cast()
            .map_err(|e| format!("Shell link IPropertyStore: {e}"))?;
        store
            .SetValue(&PKEY_APPUSERMODEL_ID, &pv)
            .map_err(|e| format!("IPropertyStore::SetValue(AppUserModelID): {e}"))?;
        store
            .Commit()
            .map_err(|e| format!("IPropertyStore::Commit: {e}"))?;

        if let Some(parent) = lnk.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("create shortcut folder {}: {e}", parent.display()))?;
        }
        let file: IPersistFile = link
            .cast()
            .map_err(|e| format!("Shell link IPersistFile: {e}"))?;
        let wl = wide(&lnk.to_string_lossy());
        file.Save(PCWSTR(wl.as_ptr()), true)
            .map_err(|e| format!("IPersistFile::Save {}: {e}", lnk.display()))?;
    }
    Ok(())
}

fn shortcut_has_aumid(lnk: &Path, aumid: &str) -> bool {
    if !lnk.is_file() {
        return false;
    }
    // SAFETY: isolated read of the shortcut's AppUserModelID property.
    unsafe {
        let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER)
        else {
            return false;
        };
        let Ok(file) = link.cast::<IPersistFile>() else {
            return false;
        };
        let wl = wide(&lnk.to_string_lossy());
        if file.Load(PCWSTR(wl.as_ptr()), STGM_READ).is_err() {
            return false;
        }
        let Ok(store) = link.cast::<IPropertyStore>() else {
            return false;
        };
        let Ok(pv) = store.GetValue(&PKEY_APPUSERMODEL_ID) else {
            return false;
        };
        propvariant_to_string(&pv).is_some_and(|value| value == aumid)
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn propvariant_lpwstr(s: &str) -> PROPVARIANT {
    let mut pv = PROPVARIANT::default();
    // SAFETY: writes a freshly allocated CoTaskMem LPWSTR into the union;
    // `Drop for PROPVARIANT` clears it with PropVariantClear.
    unsafe {
        let inner = &mut *pv.Anonymous.Anonymous;
        inner.vt = VT_LPWSTR;
        let w = wide(s);
        let mem = CoTaskMemAlloc(w.len() * 2) as *mut u16;
        assert!(!mem.is_null(), "CoTaskMemAlloc failed for AppUserModelID");
        std::ptr::copy_nonoverlapping(w.as_ptr(), mem, w.len());
        inner.Anonymous.pwszVal = PWSTR(mem);
    }
    pv
}

fn propvariant_to_string(pv: &PROPVARIANT) -> Option<String> {
    // SAFETY: reads the union only for the variant types handled below.
    unsafe {
        let inner = &*pv.Anonymous.Anonymous;
        if inner.vt == VT_LPWSTR {
            let p = inner.Anonymous.pwszVal;
            if p.is_null() {
                return None;
            }
            return p.to_string().ok();
        }
        if inner.vt == VT_BSTR {
            let b: &windows::core::BSTR = &inner.Anonymous.bstrVal;
            return Some(b.to_string());
        }
    }
    None
}

fn reg_set_string(subkey: &str, name: &str, value: &str) -> Result<(), String> {
    let w = wide(value);
    let mut bytes = Vec::with_capacity(w.len() * 2);
    for unit in &w {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    reg_write(subkey, name, &bytes, REG_SZ)
}

fn reg_set_dword(subkey: &str, name: &str, value: u32) -> Result<(), String> {
    reg_write(subkey, name, &value.to_le_bytes(), REG_DWORD)
}

fn reg_write(subkey: &str, name: &str, bytes: &[u8], kind: REG_VALUE_TYPE) -> Result<(), String> {
    // SAFETY: valid HKCU subkey/name; key is closed on every path.
    unsafe {
        let mut key = HKEY::default();
        let wsub = wide(subkey);
        let rc = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(wsub.as_ptr()),
            Some(0),
            None,
            Default::default(),
            KEY_WRITE,
            None,
            &mut key,
            None,
        );
        if rc != ERROR_SUCCESS {
            return Err(format!("RegCreateKeyExW(HKCU\\{subkey}) failed: {}", rc.0));
        }
        let wname = wide(name);
        let rc = RegSetValueExW(key, PCWSTR(wname.as_ptr()), None, kind, Some(bytes));
        let _ = RegCloseKey(key);
        if rc != ERROR_SUCCESS {
            return Err(format!(
                "RegSetValueExW(HKCU\\{subkey}\\{name}) failed: {}",
                rc.0
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use wallpaper_core::GenerationParams;

    fn job(status: JobStatus, stage: &str, step: u32, total: u32, ms: u64) -> Job {
        Job {
            id: "job-1".into(),
            status,
            priority: 0,
            params: GenerationParams::default(),
            created_at: String::new(),
            started_at: None,
            finished_at: None,
            error: None,
            image_path: None,
            history_id: None,
            attempts: 1,
            stage: stage.into(),
            progress_step: step,
            progress_total: total,
            elapsed_ms: ms,
            worker_pid: None,
            wait_reasons: Vec::new(),
            stage_before_pause: String::new(),
            resume_override: false,
        }
    }

    fn test_config() -> ToastConfig {
        ToastConfig {
            aumid: "WallpaperAI.Test".into(),
            scheme: "wallpaperai".into(),
            display_name: "Wallpaper AI".into(),
            app_folder: "Wallpaper AI".into(),
            shortcut_name: "Wallpaper AI".into(),
            shortcut_target: r"C:\Program Files\WallpaperAI\WallpaperAI.exe".into(),
            shortcut_icon: r"C:\Program Files\WallpaperAI\WallpaperAI.exe".into(),
            handler_command:
                r#""C:\Program Files\WallpaperAI\WallpaperAIUserAgent.exe" --toast-action "%1""#
                    .into(),
            tag: TAG.into(),
            group: GROUP.into(),
            logo_uri: None,
        }
    }

    #[test]
    fn status_and_progress_render_live_stage_and_steps() {
        let en = ToastLang::En;
        let running = job(JobStatus::Running, "sampling", 5, 20, 1500);
        assert_eq!(progress_fraction(&running), Some(0.25));
        assert_eq!(progress_value(&running), "0.250");
        let s = format_status(&running, en);
        assert!(s.contains("step 5/20"), "{s}");
        assert!(s.contains("25%"), "{s}");
        assert!(s.contains("1.5 s"), "{s}");

        let queued = job(JobStatus::Queued, "queued", 0, 0, 0);
        assert_eq!(progress_fraction(&queued), None);
        assert_eq!(progress_value(&queued), "indeterminate");
        assert_eq!(format_status(&queued, en), "Waiting in queue");

        let loading = job(JobStatus::Running, "loading", 0, 0, 200);
        assert_eq!(progress_value(&loading), "indeterminate");
        assert!(format_status(&loading, en).starts_with("Loading model"));

        let cancelling = job(JobStatus::Running, "cancelling", 5, 20, 1600);
        assert_eq!(progress_fraction(&cancelling), None);
        assert_eq!(progress_value(&cancelling), "indeterminate");
        assert_eq!(format_status(&cancelling, en), "Cancelling...");
    }

    #[test]
    fn quiet_and_background_jobs_get_distinct_titles() {
        let mut j = job(JobStatus::Running, "sampling", 1, 20, 100);
        j.params.quiet = true;
        assert_eq!(ToastView::from_job(&j, ToastLang::En).title, "Quiet generation");
        assert_eq!(ToastView::from_job(&j, ToastLang::Ru).title, "Тихая генерация");
        j.params.quiet = false;
        j.params.source = "tray".into();
        assert_eq!(
            ToastView::from_job(&j, ToastLang::En).title,
            "Background generation"
        );
        assert_eq!(
            ToastView::from_job(&j, ToastLang::Ru).title,
            "Фоновая генерация"
        );
    }

    #[test]
    fn russian_and_english_progress_strings_are_localized() {
        let ru = ToastLang::Ru;
        let en = ToastLang::En;

        let mut j = job(JobStatus::Queued, "queued", 0, 0, 0);
        j.params.quiet = true;
        j.params.prompt = "  \n\t ".into();
        let view = ToastView::from_job(&j, ru);
        assert_eq!(view.title, "Тихая генерация");
        assert_eq!(view.progress_title, "Генерация обоев");
        assert_eq!(view.prompt, "Генерация обоев");
        assert_eq!(view.status, "В очереди");

        assert_eq!(format_status(&job(JobStatus::Queued, "queued", 0, 0, 0), en), "Waiting in queue");
        assert_eq!(format_status(&job(JobStatus::Running, "starting", 0, 0, 1500), ru), "Запуск worker — 1,5 с");
        assert_eq!(
            format_status(&job(JobStatus::Running, "starting", 0, 0, 1500), en),
            "Starting inference worker - 1.5 s"
        );
        assert_eq!(
            format_status(&job(JobStatus::Running, "loading", 0, 0, 21200), ru),
            "Загрузка модели — 21,2 с"
        );
        assert_eq!(
            format_status(&job(JobStatus::Running, "loading", 0, 0, 21200), en),
            "Loading model - 21.2 s"
        );
        assert_eq!(
            format_status(&job(JobStatus::Running, "loading", 0, 0, 65000), ru),
            "Загрузка модели — 1 мин 05 с"
        );
        assert_eq!(
            format_status(&job(JobStatus::Running, "loading", 0, 0, 65000), en),
            "Loading model - 1m 05s"
        );
        assert_eq!(
            format_status(&job(JobStatus::Running, "sampling", 3, 10, 21200), ru),
            "Генерация изображения — шаг 3/10 (30%) — 21,2 с"
        );
        assert_eq!(
            format_status(&job(JobStatus::Running, "sampling", 3, 10, 21200), en),
            "Generating image - step 3/10 (30%) - 21.2 s"
        );
        assert_eq!(
            format_status(&job(JobStatus::Running, "sampling", 0, 0, 21200), ru),
            "Генерация изображения — 21,2 с"
        );
        assert_eq!(
            format_status(&job(JobStatus::Running, "sampling", 0, 0, 21200), en),
            "Generating image - 21.2 s"
        );
        assert_eq!(
            format_status(&job(JobStatus::Running, "cancelling", 2, 20, 3000), ru),
            "Отмена…"
        );
        assert_eq!(
            format_status(&job(JobStatus::Running, "cancelling", 2, 20, 3000), en),
            "Cancelling..."
        );
        assert_eq!(format_status(&job(JobStatus::Completed, "done", 20, 20, 60000), ru), "Готово");
        assert_eq!(format_status(&job(JobStatus::Completed, "done", 20, 20, 60000), en), "Completed");
        assert_eq!(format_status(&job(JobStatus::Failed, "failed", 0, 0, 0), ru), "Ошибка генерации");
        assert_eq!(format_status(&job(JobStatus::Failed, "failed", 0, 0, 0), en), "Generation failed");
        let mut failed = job(JobStatus::Failed, "failed", 0, 0, 0);
        failed.error = Some("CUDA out of memory".into());
        assert_eq!(format_status(&failed, ru), "CUDA out of memory");
        assert_eq!(format_status(&job(JobStatus::Cancelled, "", 0, 0, 0), ru), "Отменено");
        assert_eq!(format_status(&job(JobStatus::Cancelled, "", 0, 0, 0), en), "Cancelled");
        assert_eq!(format_status(&job(JobStatus::Interrupted, "", 0, 0, 0), ru), "Прервано");
        assert_eq!(format_status(&job(JobStatus::Interrupted, "", 0, 0, 0), en), "Interrupted");
        let mut interrupted = job(JobStatus::Interrupted, "", 0, 0, 0);
        interrupted.error = Some("service restarted".into());
        assert_eq!(format_status(&interrupted, ru), "service restarted");

        // Common stage names are mapped to Russian; unknown stages keep the
        // existing capitalized label with a Russian em-dash separator.
        assert_eq!(
            format_status(&job(JobStatus::Running, "preparing", 0, 0, 2100), ru),
            "Подготовка — 2,1 с"
        );
        assert_eq!(
            format_status(&job(JobStatus::Running, "executing", 0, 0, 2100), ru),
            "Выполнение — 2,1 с"
        );
        assert_eq!(
            format_status(&job(JobStatus::Running, "tiling", 0, 0, 2100), ru),
            "Тайлинг — 2,1 с"
        );
        assert_eq!(
            format_status(&job(JobStatus::Running, "decode", 0, 0, 2100), ru),
            "Декодирование — 2,1 с"
        );
        assert_eq!(
            format_status(&job(JobStatus::Running, "vae_decode", 0, 0, 2100), ru),
            "Декодирование — 2,1 с"
        );
        assert_eq!(
            format_status(&job(JobStatus::Running, "compiling", 0, 0, 2100), ru),
            "Компиляция — 2,1 с"
        );
        assert_eq!(
            format_status(&job(JobStatus::Running, "saving", 0, 0, 2100), ru),
            "Сохранение — 2,1 с"
        );
        assert_eq!(
            format_status(&job(JobStatus::Running, "post_process", 0, 0, 2100), ru),
            "Post process — 2,1 с"
        );
        assert_eq!(
            format_status(&job(JobStatus::Running, "post_process", 0, 0, 2100), en),
            "Post process - 2.1 s"
        );

        assert_eq!(fmt_elapsed(21_200, en), "21.2 s");
        assert_eq!(fmt_elapsed(21_200, ru), "21,2 с");
        assert_eq!(fmt_elapsed(65_000, en), "1m 05s");
        assert_eq!(fmt_elapsed(65_000, ru), "1 мин 05 с");
    }

    #[test]
    fn toast_language_codes_map_to_russian_or_english() {
        assert_eq!(ToastLang::from_code("ru"), ToastLang::Ru);
        assert_eq!(ToastLang::from_code("RU"), ToastLang::Ru);
        assert_eq!(ToastLang::from_code(" Ru "), ToastLang::Ru);
        assert_eq!(ToastLang::from_code("en"), ToastLang::En);
        assert_eq!(ToastLang::from_code("EN"), ToastLang::En);
        assert_eq!(ToastLang::from_code(""), ToastLang::En);
        assert_eq!(ToastLang::from_code("de"), ToastLang::En);
        // The machine display language is either English or Russian here.
        assert!(matches!(ToastLang::system_default(), ToastLang::En | ToastLang::Ru));
    }

    #[test]
    fn progress_toast_xml_contains_progress_binding_and_cancel_action() {
        let mut j = job(JobStatus::Running, "sampling", 10, 20, 7000);
        j.id = "abc-123".into();
        j.params.quiet = true;
        j.params.prompt = "rainy <city> & \"neon\"".into();
        let view = ToastView::from_job(&j, ToastLang::En);
        let xml = build_progress_xml(&test_config(), &view, ToastLang::En);
        assert!(xml.contains(r#"<progress title="Generating wallpaper" value="{progressValue}" status="{progressStatus}" />"#), "{xml}");
        assert!(xml.contains(r#"<action content="Cancel" arguments="wallpaperai:cancel/abc-123" activationType="protocol" />"#), "{xml}");
        assert!(xml.contains(r#"launch="wallpaperai:open""#), "{xml}");
        assert!(
            xml.contains("rainy &lt;city&gt; &amp; &quot;neon&quot;"),
            "{xml}"
        );
        assert!(xml.contains("<text>Quiet generation</text>"), "{xml}");
        assert!(xml.contains(r#"<audio silent="true" />"#), "{xml}");
        assert!(!xml.contains("appLogoOverride"), "{xml}");
        let doc = XmlDocument::new().expect("xml document");
        doc.LoadXml(&HSTRING::from(xml.as_str()))
            .expect("progress toast XML must be well-formed");

        let ru_view = ToastView::from_job(&j, ToastLang::Ru);
        let ru_xml = build_progress_xml(&test_config(), &ru_view, ToastLang::Ru);
        assert!(ru_xml.contains(r#"<progress title="Генерация обоев" value="{progressValue}" status="{progressStatus}" />"#), "{ru_xml}");
        assert!(ru_xml.contains(r#"<action content="Отмена" arguments="wallpaperai:cancel/abc-123" activationType="protocol" />"#), "{ru_xml}");
        assert!(ru_xml.contains("<text>Тихая генерация</text>"), "{ru_xml}");
        let doc = XmlDocument::new().expect("xml document");
        doc.LoadXml(&HSTRING::from(ru_xml.as_str()))
            .expect("Russian progress toast XML must be well-formed");
    }

    #[test]
    fn toast_xml_includes_app_logo_override_when_configured() {
        let mut cfg = test_config();
        cfg.logo_uri = Some(
            "file:///C:/Users/%D0%98%D0%B2%D0%B0%D0%BD/AppData/Local/WallpaperAI/toast-icon.png"
                .into(),
        );
        let logo = r#"<image placement="appLogoOverride" hint-crop="circle" src="file:///C:/Users/%D0%98%D0%B2%D0%B0%D0%BD/AppData/Local/WallpaperAI/toast-icon.png" alt="Wallpaper AI" />"#;
        let doc = XmlDocument::new().expect("xml document");

        let mut j = job(JobStatus::Running, "sampling", 1, 10, 1000);
        j.id = "job-logo".into();
        let view = ToastView::from_job(&j, ToastLang::En);
        let progress = build_progress_xml(&cfg, &view, ToastLang::En);
        assert!(progress.contains(logo), "{progress}");
        assert!(
            progress.find(logo).unwrap() < progress.find("<text>").unwrap(),
            "app logo must precede the texts: {progress}"
        );
        doc.LoadXml(&HSTRING::from(progress.as_str()))
            .expect("progress XML with logo must be well-formed");

        let completion = CompletionToastView::new(
            "Wallpaper image ready",
            "cat",
            None,
            None,
            Some("Set wallpaper"),
            Some("job-logo"),
        );
        let xml = build_completion_xml(&cfg, &completion);
        assert!(xml.contains(logo), "{xml}");
        assert!(
            xml.find(logo).unwrap() < xml.find("<text>").unwrap(),
            "app logo must precede the texts: {xml}"
        );
        doc.LoadXml(&HSTRING::from(xml.as_str()))
            .expect("completion XML with logo must be well-formed");

        // Without logo_uri no appLogoOverride is emitted in either toast.
        let no_logo = build_progress_xml(&test_config(), &view, ToastLang::En);
        assert!(!no_logo.contains("appLogoOverride"), "{no_logo}");
        let no_logo = build_completion_xml(&test_config(), &completion);
        assert!(!no_logo.contains("appLogoOverride"), "{no_logo}");
    }

    #[test]
    fn prompt_is_cleaned_and_truncated_on_char_boundaries() {
        assert_eq!(clean_prompt("  a\n\tb  c  ", ToastLang::En), "a b c");
        let long = "я".repeat(250);
        let cleaned = clean_prompt(&long, ToastLang::En);
        assert_eq!(cleaned.chars().count(), 200);
        assert!(cleaned.ends_with('…'));
        assert_eq!(clean_prompt("   ", ToastLang::En), "Wallpaper generation");
        assert_eq!(clean_prompt("   ", ToastLang::Ru), "Генерация обоев");
    }

    #[test]
    fn notification_data_carries_bound_values_and_sequence() {
        let j = job(JobStatus::Running, "sampling", 15, 20, 1200);
        let view = ToastView::from_job(&j, ToastLang::En);
        let data = progress_notification_data(&view, 7).expect("notification data");
        let values = data.Values().expect("values");
        let got_value = values
            .Lookup(&HSTRING::from("progressValue"))
            .expect("progressValue")
            .to_string();
        let got_status = values
            .Lookup(&HSTRING::from("progressStatus"))
            .expect("progressStatus")
            .to_string();
        assert_eq!(values.Size().expect("size"), 2);
        assert_eq!(got_value, "0.750");
        assert_eq!(got_status, "Generating image - step 15/20 (75%) - 1.2 s");
        assert_eq!(data.SequenceNumber().expect("seq"), 7);

        let ru_view = ToastView::from_job(&j, ToastLang::Ru);
        let data = progress_notification_data(&ru_view, 8).expect("ru notification data");
        let values = data.Values().expect("ru values");
        let got_status = values
            .Lookup(&HSTRING::from("progressStatus"))
            .expect("progressStatus")
            .to_string();
        assert_eq!(got_status, "Генерация изображения — шаг 15/20 (75%) — 1,2 с");
    }

    #[test]
    fn toast_action_uri_is_parsed_and_validated() {
        assert_eq!(parse_action("wallpaperai:open"), Some(ToastAction::Open));
        assert_eq!(
            parse_action("wallpaperai:cancel/probe-job-1"),
            Some(ToastAction::Cancel {
                job_id: "probe-job-1".into()
            })
        );
        assert_eq!(
            parse_action("WallpaperAI:cancel/ABC_123"),
            Some(ToastAction::Cancel {
                job_id: "ABC_123".into()
            })
        );
        assert_eq!(
            parse_action("wallpaperai:apply/probe-job-1"),
            Some(ToastAction::Apply {
                job_id: "probe-job-1".into()
            })
        );
        assert_eq!(
            parse_action("WallpaperAI:APPLY/ABC_123"),
            Some(ToastAction::Apply {
                job_id: "ABC_123".into()
            })
        );
        assert_eq!(parse_action("wallpaperai:undo"), Some(ToastAction::Undo));
        assert_eq!(parse_action("WallpaperAI:UNDO"), Some(ToastAction::Undo));
        assert_eq!(
            parse_action_for_scheme("wallpaperai-toastprobe", "wallpaperai-toastprobe:undo"),
            Some(ToastAction::Undo)
        );
        assert_eq!(
            parse_action_for_scheme("wallpaperai-toastprobe", "wallpaperai-toastprobe:open"),
            Some(ToastAction::Open)
        );
        assert_eq!(
            parse_action_for_scheme("wallpaperai-toastprobe", "wallpaperai-toastprobe:apply/job-2"),
            Some(ToastAction::Apply {
                job_id: "job-2".into()
            })
        );
        assert_eq!(parse_action("wallpaperai:undo/job-1"), None);
        assert_eq!(parse_action("wallpaperai:undo/"), None);
        assert_eq!(parse_action("other:undo"), None);
        assert_eq!(parse_action("other:open"), None);
        assert_eq!(parse_action("other:apply/job-1"), None);
        assert_eq!(parse_action("wallpaperai:cancel/"), None);
        assert_eq!(parse_action("wallpaperai:cancel/a b"), None);
        assert_eq!(parse_action("wallpaperai:cancel/a&b"), None);
        assert_eq!(parse_action("wallpaperai:cancel/a/b"), None);
        assert_eq!(parse_action("wallpaperai:apply/"), None);
        assert_eq!(parse_action("wallpaperai:apply/a b"), None);
        assert_eq!(parse_action("wallpaperai:apply/a&b"), None);
        assert_eq!(parse_action("wallpaperai:apply/a/b"), None);
        let too_long = format!("wallpaperai:apply/{}", "a".repeat(81));
        assert_eq!(parse_action(&too_long), None);
        let max_len = format!("wallpaperai:apply/{}", "a".repeat(80));
        assert_eq!(
            parse_action(&max_len),
            Some(ToastAction::Apply {
                job_id: "a".repeat(80)
            })
        );
        assert_eq!(parse_action("wallpaperai:delete/job-1"), None);
        assert_eq!(parse_action("wallpaperai"), None);
        assert_eq!(parse_action("wallpaperai:open/extra"), None);
    }

    #[test]
    fn completion_toast_xml_contains_preview_and_undo_action_only_when_requested() {
        let cfg = test_config();
        let view = CompletionToastView {
            title: "Обои обновлены".into(),
            body: "кот <на> & \"крыше\"".into(),
            image_uri: Some(
                "file:///C:/Users/%D0%98%D0%B2%D0%B0%D0%BD/Pictures/Wallpaper%20AI/a%20%26%20b.png"
                    .into(),
            ),
            undo_label: Some("Отменить применение".into()),
            apply_label: None,
            apply_job_id: None,
        };
        let xml = build_completion_xml(&cfg, &view);
        assert!(xml.contains("<text>Обои обновлены</text>"), "{xml}");
        assert!(
            xml.contains("<text>кот &lt;на&gt; &amp; &quot;крыше&quot;</text>"),
            "{xml}"
        );
        assert!(
            xml.contains(
                r#"<image placement="hero" src="file:///C:/Users/%D0%98%D0%B2%D0%B0%D0%BD/Pictures/Wallpaper%20AI/a%20%26%20b.png" alt="Обои обновлены" />"#
            ),
            "{xml}"
        );
        assert!(
            xml.contains(
                r#"<action content="Отменить применение" arguments="wallpaperai:undo" activationType="protocol" />"#
            ),
            "{xml}"
        );
        assert!(xml.contains(r#"launch="wallpaperai:open""#), "{xml}");
        assert!(!xml.contains("wai-progress"), "{xml}");
        let doc = XmlDocument::new().expect("xml document");
        doc.LoadXml(&HSTRING::from(xml.as_str()))
            .expect("completion toast XML must be well-formed");

        // Generated-only notification: preview image, no undo button.
        let preview_only = CompletionToastView {
            title: "Изображение готово".into(),
            body: "кот".into(),
            image_uri: Some("file:///C:/img.png".into()),
            undo_label: None,
            apply_label: None,
            apply_job_id: None,
        };
        let xml = build_completion_xml(&cfg, &preview_only);
        assert!(
            xml.contains(
                r#"<image placement="hero" src="file:///C:/img.png" alt="Изображение готово" />"#
            ),
            "{xml}"
        );
        assert!(!xml.contains("<actions>"), "{xml}");
        assert!(!xml.contains("wallpaperai:undo"), "{xml}");

        // Generic notification (no preview, no undo) stays valid.
        let plain = CompletionToastView {
            title: "Wallpaper AI".into(),
            body: "New wallpaper generated".into(),
            image_uri: None,
            undo_label: None,
            apply_label: None,
            apply_job_id: None,
        };
        let xml = build_completion_xml(&cfg, &plain);
        assert!(!xml.contains("<image"), "{xml}");
        assert!(!xml.contains("<actions>"), "{xml}");

        // XML special characters in a URI are escaped as well.
        let escaped = CompletionToastView {
            title: "Wallpaper updated".into(),
            body: "a cat".into(),
            image_uri: Some("file:///C:/a&b.png".into()),
            undo_label: None,
            apply_label: None,
            apply_job_id: None,
        };
        let xml = build_completion_xml(&cfg, &escaped);
        assert!(xml.contains(r#"src="file:///C:/a&amp;b.png""#), "{xml}");
        doc.LoadXml(&HSTRING::from(xml.as_str()))
            .expect("escaped completion toast XML must be well-formed");
    }

    #[test]
    fn completion_toast_actions_support_apply_only_undo_only_both_and_none() {
        let cfg = test_config();
        let doc = XmlDocument::new().expect("xml document");

        // Apply only (generated-only job, desktop not applied).
        let apply_only = CompletionToastView::new(
            "Wallpaper image ready",
            "A cat on a roof",
            None,
            None,
            Some(" Set wallpaper "),
            Some(" job-42 "),
        );
        assert_eq!(apply_only.apply_label.as_deref(), Some("Set wallpaper"));
        assert_eq!(apply_only.apply_job_id.as_deref(), Some("job-42"));
        let xml = build_completion_xml(&cfg, &apply_only);
        assert!(
            xml.contains(
                r#"<action content="Set wallpaper" arguments="wallpaperai:apply/job-42" activationType="protocol" />"#
            ),
            "{xml}"
        );
        assert!(xml.contains("<actions>"), "{xml}");
        assert!(!xml.contains("wallpaperai:undo"), "{xml}");
        assert!(!xml.contains("wallpaperai:cancel"), "{xml}");
        doc.LoadXml(&HSTRING::from(xml.as_str()))
            .expect("apply-only XML must be well-formed");

        // Undo only (desktop was applied by the job).
        let undo_only = CompletionToastView::new(
            "Обои обновлены",
            "кот",
            None,
            Some("Отменить применение"),
            None,
            None,
        );
        let xml = build_completion_xml(&cfg, &undo_only);
        assert!(
            xml.contains(
                r#"<action content="Отменить применение" arguments="wallpaperai:undo" activationType="protocol" />"#
            ),
            "{xml}"
        );
        assert!(!xml.contains("wallpaperai:apply/"), "{xml}");
        doc.LoadXml(&HSTRING::from(xml.as_str()))
            .expect("undo-only XML must be well-formed");

        // Both: apply comes before undo.
        let both = CompletionToastView::new(
            "Обои обновлены",
            "кот",
            None,
            Some("Отменить применение"),
            Some("Установить обои"),
            Some("job-7"),
        );
        let xml = build_completion_xml(&cfg, &both);
        let apply_pos = xml
            .find(r#"arguments="wallpaperai:apply/job-7""#)
            .expect("apply action");
        let undo_pos = xml
            .find(r#"arguments="wallpaperai:undo""#)
            .expect("undo action");
        assert!(apply_pos < undo_pos, "{xml}");
        assert!(
            xml.contains(
                r#"<action content="Установить обои" arguments="wallpaperai:apply/job-7" activationType="protocol" />"#
            ),
            "{xml}"
        );
        assert!(
            xml.contains(
                r#"<action content="Отменить применение" arguments="wallpaperai:undo" activationType="protocol" />"#
            ),
            "{xml}"
        );
        doc.LoadXml(&HSTRING::from(xml.as_str()))
            .expect("apply+undo XML must be well-formed");

        // Empty/whitespace labels, missing or invalid job ids -> no actions.
        let no_actions = CompletionToastView::new(
            "Title",
            "Body",
            None,
            Some("   "),
            Some("  "),
            Some("job-1"),
        );
        assert!(no_actions.undo_label.is_none());
        assert!(no_actions.apply_label.is_none());
        assert!(!build_completion_xml(&cfg, &no_actions).contains("<actions>"));
        let invalid_id =
            CompletionToastView::new("Title", "Body", None, None, Some("Set"), Some("bad id&"));
        assert!(invalid_id.apply_job_id.is_none());
        assert!(!build_completion_xml(&cfg, &invalid_id).contains("<actions>"));
        let label_without_id =
            CompletionToastView::new("Title", "Body", None, None, Some("Set wallpaper"), None);
        assert!(!build_completion_xml(&cfg, &label_without_id).contains("<actions>"));
        // Struct-literal views are validated again by the XML builder.
        let raw_invalid = CompletionToastView {
            title: "Title".into(),
            body: "Body".into(),
            image_uri: None,
            undo_label: Some("   ".into()),
            apply_label: Some("Set wallpaper".into()),
            apply_job_id: Some("bad/id".into()),
        };
        assert!(!build_completion_xml(&cfg, &raw_invalid).contains("<actions>"));

        // XML special characters in the apply label are escaped.
        let escaped = CompletionToastView::new(
            "Title",
            "Body",
            None,
            None,
            Some("Set <wallpaper> & \"go\""),
            Some("job-9"),
        );
        let xml = build_completion_xml(&cfg, &escaped);
        assert!(
            xml.contains(
                r#"<action content="Set &lt;wallpaper&gt; &amp; &quot;go&quot;" arguments="wallpaperai:apply/job-9" activationType="protocol" />"#
            ),
            "{xml}"
        );
        doc.LoadXml(&HSTRING::from(xml.as_str()))
            .expect("escaped action XML must be well-formed");
    }

    #[test]
    fn file_uri_encodes_windows_paths_for_toast_preview() {
        let uri = file_uri_from_path(Path::new(
            r"C:\Users\Иван\Pictures\Wallpaper AI\pic #1 & 50%.png",
        ));
        assert_eq!(
            uri.as_deref(),
            Some("file:///C:/Users/%D0%98%D0%B2%D0%B0%D0%BD/Pictures/Wallpaper%20AI/pic%20%231%20%26%2050%25.png")
        );
        assert_eq!(
            file_uri_from_path(Path::new(r"\\?\C:\Temp\a b.png")).as_deref(),
            Some("file:///C:/Temp/a%20b.png")
        );
        assert_eq!(
            file_uri_from_path(Path::new(r"\\server\share\wall paper\a.png")).as_deref(),
            Some("file://server/share/wall%20paper/a.png")
        );
        assert_eq!(file_uri_from_path(Path::new(r"relative\a.png")), None);
        assert_eq!(file_uri_from_path(Path::new("")), None);
    }

    #[test]
    fn preview_image_uri_requires_existing_supported_image() {
        let dir = std::env::temp_dir().join(format!("wai-toast-preview-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let img = dir.join("preview image #1.png");
        std::fs::write(&img, b"png").unwrap();
        let uri = preview_image_uri(Some(&img.to_string_lossy())).expect("preview uri");
        assert!(uri.starts_with("file:///"), "{uri}");
        assert!(uri.ends_with("/preview%20image%20%231.png"), "{uri}");
        assert!(preview_image_uri(None).is_none());
        assert!(preview_image_uri(Some("")).is_none());
        let txt = dir.join("notes.txt");
        std::fs::write(&txt, b"x").unwrap();
        assert!(preview_image_uri(Some(&txt.to_string_lossy())).is_none());
        assert!(preview_image_uri(Some(&dir.join("missing.png").to_string_lossy())).is_none());
        let view = CompletionToastView::new(
            " Обои обновлены ",
            " кот ",
            Some(&img.to_string_lossy()),
            Some(" Отменить применение "),
            Some(" Установить обои "),
            Some(" job-2 "),
        );
        assert_eq!(view.title, "Обои обновлены");
        assert_eq!(view.body, "кот");
        assert!(view.image_uri.is_some());
        assert_eq!(view.undo_label.as_deref(), Some("Отменить применение"));
        assert_eq!(view.apply_label.as_deref(), Some("Установить обои"));
        assert_eq!(view.apply_job_id.as_deref(), Some("job-2"));
        let no_undo = CompletionToastView::new(
            "Image generated",
            "cat",
            None,
            Some("  "),
            Some("   "),
            Some("bad id"),
        );
        assert!(no_undo.image_uri.is_none());
        assert!(no_undo.undo_label.is_none());
        assert!(no_undo.apply_label.is_none());
        assert!(no_undo.apply_job_id.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn toast_logo_helper_writes_embedded_icon_and_returns_file_uri() {
        assert!(TOAST_ICON_PNG.starts_with(b"\x89PNG\r\n\x1a\n"));
        let path = toast_icon_path();
        assert_eq!(path.file_name().and_then(|n| n.to_str()), Some("toast-icon.png"));
        assert_eq!(
            path.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str()),
            Some("WallpaperAI")
        );

        let dir = std::env::temp_dir().join(format!("wai-toast-icon-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let icon = dir.join("WallpaperAI").join("toast-icon.png");
        // First write creates parent directories and writes the embedded PNG.
        assert!(ensure_logo_file(&icon, TOAST_ICON_PNG));
        assert_eq!(std::fs::read(&icon).unwrap(), TOAST_ICON_PNG);
        let uri = file_uri_from_path(&icon).expect("icon file URI");
        assert!(uri.starts_with("file:///"), "{uri}");
        assert!(uri.ends_with("/WallpaperAI/toast-icon.png"), "{uri}");

        // Identical content is accepted without rewriting the file.
        let mut perms = std::fs::metadata(&icon).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&icon, perms).unwrap();
        assert!(ensure_logo_file(&icon, TOAST_ICON_PNG));
        let mut perms = std::fs::metadata(&icon).unwrap().permissions();
        perms.set_readonly(false);
        std::fs::set_permissions(&icon, perms).unwrap();

        // Stale content is rewritten.
        std::fs::write(&icon, b"stale").unwrap();
        assert!(ensure_logo_file(&icon, TOAST_ICON_PNG));
        assert_eq!(std::fs::read(&icon).unwrap(), TOAST_ICON_PNG);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn production_config_uses_sibling_gui_and_protocol_handler() {
        let tmp = std::env::temp_dir().join(format!("wai-toast-cfg-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp);
        let gui = tmp.join("WallpaperAI.exe");
        let agent = tmp.join("WallpaperAIUserAgent.exe");
        std::fs::write(&gui, b"gui").unwrap();
        let cfg = ToastConfig::production(&agent);
        assert_eq!(cfg.aumid, "WallpaperAI.Desktop");
        assert_eq!(cfg.scheme, "wallpaperai");
        assert_eq!(cfg.shortcut_target, gui.to_string_lossy());
        assert_eq!(
            cfg.handler_command,
            format!("\"{}\" --toast-action \"%1\"", agent.display())
        );
        assert_eq!(cfg.open_uri(), "wallpaperai:open");
        assert_eq!(cfg.cancel_uri("job-9"), "wallpaperai:cancel/job-9");
        assert_eq!(cfg.apply_uri("job-9"), "wallpaperai:apply/job-9");
        assert_eq!(cfg.undo_uri(), "wallpaperai:undo");
        assert!(cfg.logo_uri.is_none());
        // Without a sibling GUI the shortcut falls back to the agent path.
        let _ = std::fs::remove_file(&gui);
        let cfg = ToastConfig::production(&agent);
        assert_eq!(cfg.shortcut_target, agent.to_string_lossy());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn shortcut_roundtrip_stores_and_reads_aumid() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let tmp = std::env::temp_dir().join(format!("wai-toast-lnk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let lnk = tmp.join("probe.lnk");
        let mut cfg = test_config();
        cfg.shortcut_target = std::env::current_exe()
            .unwrap()
            .to_string_lossy()
            .to_string();
        cfg.shortcut_icon = cfg.shortcut_target.clone();
        write_shortcut(&lnk, &cfg).expect("write shortcut");
        assert!(shortcut_has_aumid(&lnk, "WallpaperAI.Test"));
        assert!(!shortcut_has_aumid(&lnk, "WallpaperAI.Other"));
        assert!(!shortcut_has_aumid(
            &tmp.join("missing.lnk"),
            "WallpaperAI.Test"
        ));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
