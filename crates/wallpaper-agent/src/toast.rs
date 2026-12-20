//! Native Windows 11 toast notifications for quiet/background generation.
//!
//! Instead of drawing a custom window, the agent asks the Windows Shell
//! (`Windows.UI.Notifications`) for a real system toast. The toast shows the
//! generation title, the prompt, a live `<progress>` bar bound to
//! `NotificationData` (updated with `ToastNotifier.UpdateWithTagAndGroup`), and
//! a native **Cancel** button.
//!
//! Unpackaged desktop apps need an Application User Model ID (AUMID) that is
//! backed by a Start Menu shortcut carrying `System.AppUserModel.ID`, plus the
//! per-user `AppUserModelId` registration. Cancel/open actions use protocol
//! activation (`wallpaperai:cancel/<job-id>`, `wallpaperai:open`); the URI is
//! delivered back to `WallpaperAIUserAgent.exe --toast-action <uri>`.
//!
//! Only quiet/background jobs are ever sent here by the service
//! (`Response::AgentActions.notification_job`); ordinary foreground generation
//! in the open GUI window shows no toast.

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
/// Notification tag (max 16 characters) and group used to update/remove one toast.
pub const TAG: &str = "wai-progress";
pub const GROUP: &str = "wallpaperai";
/// Minimum interval between live progress updates of the same toast.
const UPDATE_INTERVAL: Duration = Duration::from_millis(500);

const PKEY_APPUSERMODEL_ID: PROPERTYKEY = PROPERTYKEY {
    fmtid: windows::core::GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
    pid: 5,
};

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
        }
    }

    pub fn open_uri(&self) -> String {
        format!("{}:open", self.scheme)
    }

    pub fn cancel_uri(&self, job_id: &str) -> String {
        format!("{}:cancel/{}", self.scheme, job_id)
    }
}

/// Action encoded in a toast activation URI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToastAction {
    Open,
    Cancel { job_id: String },
}

/// Parse `wallpaperai:open` or `wallpaperai:cancel/<job-id>` for the
/// production scheme. Anything else (wrong scheme, malformed/unsafe job id) is
/// rejected and ignored by the protocol handler.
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
    let (verb, job_id) = rest.split_once('/')?;
    if !verb.eq_ignore_ascii_case("cancel") {
        return None;
    }
    let valid_id = !job_id.is_empty()
        && job_id.len() <= 80
        && job_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if valid_id {
        Some(ToastAction::Cancel {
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
    pub fn from_job(job: &Job) -> Self {
        let title = if job.params.quiet {
            "Quiet generation"
        } else {
            "Background generation"
        };
        Self {
            title: title.into(),
            prompt: clean_prompt(&job.params.prompt),
            progress_title: "Generating wallpaper".into(),
            status: format_status(job),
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

/// Human-readable status line inside the progress toast.
fn format_status(job: &Job) -> String {
    let elapsed = fmt_elapsed(job.elapsed_ms);
    if job.stage == "cancelling" {
        return "Cancelling...".into();
    }
    match job.status {
        JobStatus::Queued => "Waiting in queue".into(),
        JobStatus::Running => match job.stage.as_str() {
            "starting" => format!("Starting inference worker - {elapsed}"),
            "loading" => format!("Loading model - {elapsed}"),
            "sampling" | "" => {
                if job.progress_total > 0 {
                    let pct = (progress_fraction(job).unwrap_or(0.0) * 100.0).round() as u32;
                    format!(
                        "Generating image - step {}/{} ({}%) - {}",
                        job.progress_step, job.progress_total, pct, elapsed
                    )
                } else {
                    format!("Generating image - {elapsed}")
                }
            }
            other => format!("{} - {}", stage_label(other), elapsed),
        },
        JobStatus::Completed => "Completed".into(),
        JobStatus::Failed => job
            .error
            .clone()
            .unwrap_or_else(|| "Generation failed".into()),
        JobStatus::Cancelled => "Cancelled".into(),
        JobStatus::Interrupted => job.error.clone().unwrap_or_else(|| "Interrupted".into()),
    }
}

fn fmt_elapsed(ms: u64) -> String {
    if ms < 60_000 {
        format!("{:.1} s", ms as f64 / 1000.0)
    } else {
        let secs = ms / 1000;
        format!("{}m {:02}s", secs / 60, secs % 60)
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
fn clean_prompt(prompt: &str) -> String {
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
        return "Wallpaper generation".into();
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

/// ToastGeneric XML with a native progress bar. `progressValue` and
/// `progressStatus` are data-bound placeholders supplied through
/// `NotificationData` on `Show` and every `UpdateWithTagAndGroup`.
pub fn build_progress_xml(config: &ToastConfig, view: &ToastView) -> String {
    format!(
        r#"<toast activationType="protocol" launch="{launch}">
  <visual>
    <binding template="ToastGeneric">
      <text>{title}</text>
      <text>{prompt}</text>
      <progress title="{ptitle}" value="{{progressValue}}" status="{{progressStatus}}" />
    </binding>
  </visual>
  <actions>
    <action content="Cancel" arguments="{cancel}" activationType="protocol" />
  </actions>
  <audio silent="true" />
</toast>"#,
        launch = escape_xml(&config.open_uri()),
        title = escape_xml(&view.title),
        prompt = escape_xml(&view.prompt),
        ptitle = escape_xml(&view.progress_title),
        cancel = escape_xml(&config.cancel_uri(&view.job_id)),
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
    state: ToastState,
    seq: u32,
    last_update: Option<Instant>,
    disabled_logged: bool,
}

impl NativeToasts {
    pub fn new(config: ToastConfig) -> Self {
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
            state: ToastState::default(),
            seq: 0,
            last_update: None,
            disabled_logged: false,
        }
    }

    /// Show/update the progress toast for `job`, or remove it when `None`
    /// (job finished, notifications disabled, service unreachable, exit).
    pub fn sync(&mut self, job: Option<&Job>) {
        let Some(job) = job else {
            self.hide();
            return;
        };
        let view = ToastView::from_job(job);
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
        let xml = build_progress_xml(&self.config, view);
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
        }
    }

    #[test]
    fn status_and_progress_render_live_stage_and_steps() {
        let running = job(JobStatus::Running, "sampling", 5, 20, 1500);
        assert_eq!(progress_fraction(&running), Some(0.25));
        assert_eq!(progress_value(&running), "0.250");
        let s = format_status(&running);
        assert!(s.contains("step 5/20"), "{s}");
        assert!(s.contains("25%"), "{s}");
        assert!(s.contains("1.5 s"), "{s}");

        let queued = job(JobStatus::Queued, "queued", 0, 0, 0);
        assert_eq!(progress_fraction(&queued), None);
        assert_eq!(progress_value(&queued), "indeterminate");
        assert_eq!(format_status(&queued), "Waiting in queue");

        let loading = job(JobStatus::Running, "loading", 0, 0, 200);
        assert_eq!(progress_value(&loading), "indeterminate");
        assert!(format_status(&loading).starts_with("Loading model"));

        let cancelling = job(JobStatus::Running, "cancelling", 5, 20, 1600);
        assert_eq!(progress_fraction(&cancelling), None);
        assert_eq!(progress_value(&cancelling), "indeterminate");
        assert_eq!(format_status(&cancelling), "Cancelling...");
    }

    #[test]
    fn quiet_and_background_jobs_get_distinct_titles() {
        let mut j = job(JobStatus::Running, "sampling", 1, 20, 100);
        j.params.quiet = true;
        assert_eq!(ToastView::from_job(&j).title, "Quiet generation");
        j.params.quiet = false;
        j.params.source = "tray".into();
        assert_eq!(ToastView::from_job(&j).title, "Background generation");
    }

    #[test]
    fn progress_toast_xml_contains_progress_binding_and_cancel_action() {
        let mut j = job(JobStatus::Running, "sampling", 10, 20, 7000);
        j.id = "abc-123".into();
        j.params.quiet = true;
        j.params.prompt = "rainy <city> & \"neon\"".into();
        let view = ToastView::from_job(&j);
        let xml = build_progress_xml(&test_config(), &view);
        assert!(xml.contains(r#"<progress title="Generating wallpaper" value="{progressValue}" status="{progressStatus}" />"#), "{xml}");
        assert!(xml.contains(r#"<action content="Cancel" arguments="wallpaperai:cancel/abc-123" activationType="protocol" />"#), "{xml}");
        assert!(xml.contains(r#"launch="wallpaperai:open""#), "{xml}");
        assert!(
            xml.contains("rainy &lt;city&gt; &amp; &quot;neon&quot;"),
            "{xml}"
        );
        assert!(xml.contains("<text>Quiet generation</text>"), "{xml}");
        assert!(xml.contains(r#"<audio silent="true" />"#), "{xml}");
    }

    #[test]
    fn prompt_is_cleaned_and_truncated_on_char_boundaries() {
        assert_eq!(clean_prompt("  a\n\tb  c  "), "a b c");
        let long = "я".repeat(250);
        let cleaned = clean_prompt(&long);
        assert_eq!(cleaned.chars().count(), 200);
        assert!(cleaned.ends_with('…'));
        assert_eq!(clean_prompt("   "), "Wallpaper generation");
    }

    #[test]
    fn notification_data_carries_bound_values_and_sequence() {
        let j = job(JobStatus::Running, "sampling", 15, 20, 1200);
        let view = ToastView::from_job(&j);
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
            parse_action_for_scheme("wallpaperai-toastprobe", "wallpaperai-toastprobe:open"),
            Some(ToastAction::Open)
        );
        assert_eq!(parse_action("other:open"), None);
        assert_eq!(parse_action("wallpaperai:cancel/"), None);
        assert_eq!(parse_action("wallpaperai:cancel/a b"), None);
        assert_eq!(parse_action("wallpaperai:cancel/a&b"), None);
        assert_eq!(parse_action("wallpaperai:cancel/a/b"), None);
        assert_eq!(parse_action("wallpaperai:delete/job-1"), None);
        assert_eq!(parse_action("wallpaperai"), None);
        assert_eq!(parse_action("wallpaperai:open/extra"), None);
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
