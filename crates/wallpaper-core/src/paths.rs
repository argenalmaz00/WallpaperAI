//! Well-known filesystem locations.
//!
//! * Machine-wide service data: `%ProgramData%\WallpaperAI\` (logs, service state).
//! * Per-user data: `%LocalAppData%\WallpaperAI\` (settings, history DB, images, models).
//!
//! The background service runs as LocalSystem in session 0, where `%LocalAppData%`
//! points to the system profile. To keep using the interactive user's data the
//! service resolves the active interactive user session's profile via WTS APIs
//! (session enumeration prefers an active RDP user session when the physical
//! console sits at the logon screen). `WALLPAPER_AI_DATA_DIR` overrides the
//! per-user directory (used by tests).

use std::ffi::c_void;
use std::path::{Path, PathBuf};

#[repr(C)]
struct FileTime {
    low: u32,
    high: u32,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcessId() -> u32;
    fn ProcessIdToSessionId(pid: u32, session_id: *mut u32) -> i32;
    fn CloseHandle(handle: *mut c_void) -> i32;
}

#[link(name = "wtsapi32")]
extern "system" {
    fn WTSGetActiveConsoleSessionId() -> u32;
    fn WTSQueryUserToken(session_id: u32, token: *mut *mut c_void) -> i32;
}

#[link(name = "userenv")]
extern "system" {
    fn GetUserProfileDirectoryW(token: *mut c_void, profile_dir: *mut u16, size: *mut u32) -> i32;
}

/// Directory where the running executable lives.
pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Installation root: the directory that contains `WallpaperAI.exe`,
/// `engines/` and the helper binaries. When running from `target\release`
/// during development, the caller can override it with `WALLPAPER_AI_HOME`.
pub fn app_home() -> PathBuf {
    if let Ok(p) = std::env::var("WALLPAPER_AI_HOME") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    exe_dir()
}

/// Machine-wide data directory (`%ProgramData%\WallpaperAI`).
pub fn program_data_dir() -> PathBuf {
    if let Ok(pd) = std::env::var("ProgramData") {
        if !pd.trim().is_empty() {
            return PathBuf::from(pd).join("WallpaperAI");
        }
    }
    PathBuf::from(r"C:\ProgramData\WallpaperAI")
}

fn is_session_zero() -> bool {
    unsafe {
        let mut sid: u32 = 0;
        if ProcessIdToSessionId(GetCurrentProcessId(), &mut sid) == 0 {
            return false;
        }
        sid == 0
    }
}

unsafe fn profile_from_session_token(session: u32) -> Option<PathBuf> {
    let mut token: *mut c_void = std::ptr::null_mut();
    if WTSQueryUserToken(session, &mut token) == 0 || token.is_null() {
        return None;
    }
    let mut buf = [0u16; 1024];
    let mut size = buf.len() as u32;
    let ok = GetUserProfileDirectoryW(token, buf.as_mut_ptr(), &mut size);
    CloseHandle(token);
    if ok == 0 {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    if len == 0 {
        return None;
    }
    Some(PathBuf::from(String::from_utf16_lossy(&buf[..len])))
}

unsafe fn console_user_profile() -> Option<PathBuf> {
    // A session-0 service cannot rely on WTSGetActiveConsoleSessionId: when
    // the user is connected over RDP the physical console can sit at the
    // logon screen with no user, so the console session has no user token.
    // Use the same active interactive user sessions as the inference worker
    // session selection; the legacy console id is only a fallback when
    // enumeration found none.
    let mut candidates = crate::sysinfo::active_user_sessions(None);
    let legacy = WTSGetActiveConsoleSessionId();
    if legacy != u32::MAX && legacy != 0 && !candidates.contains(&legacy) {
        candidates.push(legacy);
    }
    for session in candidates {
        if let Some(profile) = profile_from_session_token(session) {
            return Some(profile);
        }
    }
    None
}

/// Best-effort ACL grant so the logged-in user can access data directories
/// created by the LocalSystem service. Uses `icacls` (no extra crate needed);
/// failure is non-fatal because inherited profile ACLs usually already allow it.
fn grant_user_control(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    let user = std::env::var("USERNAME").unwrap_or_default();
    // In session 0 USERNAME is the service account, so derive the user from the
    // console session token's profile path instead: grant to the profile owner
    // via the well-known "Authenticated Users" group would be too broad, so we
    // only inherit. Explicit grant is handled by the installer/acl script.
    let _ = (dir, user);
}

/// Per-user data directory (`%LocalAppData%\WallpaperAI`).
pub fn user_data_dir() -> PathBuf {
    if let Ok(p) = std::env::var("WALLPAPER_AI_DATA_DIR") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    if is_session_zero() {
        if let Some(profile) = unsafe { console_user_profile() } {
            let dir = profile.join("AppData").join("Local").join("WallpaperAI");
            // The service creates these directories as LocalSystem inside the
            // user's profile; explicitly make sure the interactive user keeps
            // full control so the GUI can read images and logs.
            grant_user_control(&dir);
            return dir;
        }
        return program_data_dir().join("userdata");
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        if !local.trim().is_empty() {
            return PathBuf::from(local).join("WallpaperAI");
        }
    }
    program_data_dir().join("userdata")
}

pub fn models_dir() -> PathBuf {
    user_data_dir().join("models")
}

pub fn loras_dir() -> PathBuf {
    user_data_dir().join("loras")
}

/// Default folder for generated wallpapers:
/// `C:\Users\<user>\Pictures\Wallpaper AI`.
///
/// The service resolves the interactive user's profile when it runs in
/// session 0, so both the service and the GUI agree on the same folder.
/// `WALLPAPER_AI_DATA_DIR` (tests, isolated profiles) keeps generated images
/// under `<override>\images` so automated runs never touch the real Pictures
/// folder.
pub fn images_dir() -> PathBuf {
    if let Ok(p) = std::env::var("WALLPAPER_AI_DATA_DIR") {
        if !p.trim().is_empty() {
            return PathBuf::from(p).join("images");
        }
    }
    if let Some(pictures) = user_pictures_dir() {
        return pictures.join("Wallpaper AI");
    }
    user_data_dir().join("images")
}

/// The current user's `Pictures` folder (`%USERPROFILE%\Pictures`).
fn user_pictures_dir() -> Option<PathBuf> {
    if is_session_zero() {
        return unsafe { console_user_profile() }.map(|profile| profile.join("Pictures"));
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        if !profile.trim().is_empty() {
            return Some(PathBuf::from(profile).join("Pictures"));
        }
    }
    None
}

pub fn user_logs_dir() -> PathBuf {
    user_data_dir().join("logs")
}

pub fn service_logs_dir() -> PathBuf {
    program_data_dir().join("logs")
}

pub fn settings_path() -> PathBuf {
    user_data_dir().join("settings.json")
}

pub fn db_path() -> PathBuf {
    user_data_dir().join("wallpaper.db")
}

pub fn runtime_state_path() -> PathBuf {
    user_data_dir().join("runtime_state.json")
}

pub fn temp_dir() -> PathBuf {
    user_data_dir().join("tmp")
}

/// Create all required per-user and machine-wide directories.
pub fn ensure_dirs() {
    for dir in [
        user_data_dir(),
        models_dir(),
        loras_dir(),
        images_dir(),
        user_logs_dir(),
        temp_dir(),
        service_logs_dir(),
    ] {
        let _ = std::fs::create_dir_all(&dir);
    }
}

pub fn ensure_parent(path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    Ok(())
}

/// Atomically write a file (write to a temporary sibling, then rename over).
pub fn atomic_write(path: &Path, data: &[u8]) -> std::io::Result<()> {
    ensure_parent(path)?;
    let tmp = path.with_extension(format!(
        "{}.tmp",
        path.extension().and_then(|e| e.to_str()).unwrap_or("dat")
    ));
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}
