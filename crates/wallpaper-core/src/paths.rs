//! Well-known filesystem locations.
//!
//! * Shared application data: `%ProgramData%\WallpaperAI\` (settings, history
//!   DB, schedules, models, LoRAs, logs, temp and service state). All users of
//!   the machine share this folder; the installer grants local Users modify
//!   access so both the LocalSystem service and desktop apps can write it.
//! * Generated images: `C:\Users\<user>\Pictures\Wallpaper AI\` (per-user
//!   output folder, resolved through the interactive user's profile in
//!   session 0).
//!
//! `WALLPAPER_AI_DATA_DIR` overrides the shared data root and keeps generated
//! images under `<override>\images` (used by tests and isolated runs).
//!
//! Older builds stored settings, the DB, models and LoRAs in
//! `%LocalAppData%\WallpaperAI`. The service migrates that folder once on
//! startup (`migrate_legacy_data`).

use crate::settings::Settings;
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

/// Shared application data directory (`%ProgramData%\WallpaperAI`).
///
/// `WALLPAPER_AI_DATA_DIR` overrides it (tests and isolated runs).
pub fn user_data_dir() -> PathBuf {
    if let Ok(p) = std::env::var("WALLPAPER_AI_DATA_DIR") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    program_data_dir()
}

/// Legacy per-user data directory used by builds before all data moved to
/// `%ProgramData%\WallpaperAI`. Returns `None` when an explicit
/// `WALLPAPER_AI_DATA_DIR` override is active (tests never migrate) or when
/// the legacy path equals the current root.
pub fn legacy_user_data_dir() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("WALLPAPER_AI_DATA_DIR") {
        if !p.trim().is_empty() {
            return None;
        }
    }
    let dir = if is_session_zero() {
        let profile = unsafe { console_user_profile() }?;
        profile.join("AppData").join("Local").join("WallpaperAI")
    } else {
        let local = std::env::var("LOCALAPPDATA").ok().filter(|s| !s.trim().is_empty())?;
        PathBuf::from(local).join("WallpaperAI")
    };
    if dir == user_data_dir() {
        return None;
    }
    Some(dir)
}

/// Replace a leading `from` path component in `path` with `to`, preserving
/// the rest of the path. Comparison is case-insensitive for Windows drive
/// letters and directory names, and only matches on a path boundary.
fn replace_path_prefix(path: &str, from: &str, to: &str) -> Option<String> {
    let p = path.trim_end_matches(['\\', '/']);
    let f = from.trim_end_matches(['\\', '/']);
    if f.is_empty() || p.len() < f.len() {
        return None;
    }
    let head = p.get(..f.len())?;
    if !head.eq_ignore_ascii_case(f) {
        return None;
    }
    let rest = &p[f.len()..];
    if !rest.is_empty() && !rest.starts_with('\\') && !rest.starts_with('/') {
        return None;
    }
    let mut out = to.trim_end_matches(['\\', '/']).to_string();
    out.push_str(rest);
    Some(out)
}

/// Rewrite an absolute path stored in the DB/settings after the data root
/// moved from `old_root` to `new_root`. Files that lived in the legacy
/// `images` subfolder map to the new pictures folder `new_images`.
pub fn rewrite_legacy_path(
    path: &str,
    old_root: &Path,
    new_root: &Path,
    new_images: &Path,
) -> Option<String> {
    if path.trim().is_empty() {
        return None;
    }
    let old_root = old_root.to_string_lossy();
    let new_root = new_root.to_string_lossy();
    let old_images = format!("{}\\images", old_root.trim_end_matches(['\\', '/']));
    let new_images = new_images.to_string_lossy();
    replace_path_prefix(path, &old_images, &new_images)
        .or_else(|| replace_path_prefix(path, &old_root, &new_root))
}

fn count_files(dir: &Path) -> usize {
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    rd.flatten()
        .map(|e| {
            let p = e.path();
            if p.is_dir() { count_files(&p) } else { 1 }
        })
        .sum()
}

/// Move `src` file to `dst`, creating parents. When `dst` already exists the
/// newer file wins; the older duplicate is discarded. Returns true when the
/// source no longer exists (moved, copied or resolved as duplicate).
fn move_file(src: &Path, dst: &Path) -> bool {
    if let Some(parent) = dst.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if dst.exists() {
        let src_time = std::fs::metadata(src).and_then(|m| m.modified()).ok();
        let dst_time = std::fs::metadata(dst).and_then(|m| m.modified()).ok();
        let src_newer = matches!((src_time, dst_time), (Some(s), Some(d)) if s > d);
        if src_newer {
            let _ = std::fs::remove_file(dst);
        } else {
            let _ = std::fs::remove_file(src);
            return true;
        }
    }
    if std::fs::rename(src, dst).is_ok() {
        return true;
    }
    // Cross-volume fallback: copy then remove the source.
    if std::fs::copy(src, dst).is_ok() {
        let _ = std::fs::remove_file(src);
        return true;
    }
    false
}

/// Merge `src` directory into `dst`. Returns `(moved, failed)` file counts.
fn merge_move_dir(src: &Path, dst: &Path) -> (usize, usize) {
    if !dst.exists() {
        if let Some(parent) = dst.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if std::fs::rename(src, dst).is_ok() {
            return (count_files(dst), 0);
        }
    }
    if std::fs::create_dir_all(dst).is_err() {
        return (0, count_files(src));
    }
    let Ok(rd) = std::fs::read_dir(src) else { return (0, 0) };
    let mut moved = 0usize;
    let mut failed = 0usize;
    for entry in rd.flatten() {
        let s = entry.path();
        let d = dst.join(entry.file_name());
        if s.is_dir() {
            let (m, f) = merge_move_dir(&s, &d);
            moved += m;
            failed += f;
        } else if move_file(&s, &d) {
            moved += 1;
        } else {
            failed += 1;
        }
    }
    if failed == 0 {
        let _ = std::fs::remove_dir(src);
    }
    (moved, failed)
}

/// Migrate data from the legacy `%LocalAppData%\WallpaperAI` folder into the
/// shared `%ProgramData%\WallpaperAI` folder (and legacy images into
/// `Pictures\Wallpaper AI`). Idempotent and non-destructive: existing newer
/// files at the destination win, and the legacy folder is removed only when
/// everything inside it was moved. Returns true when a migration ran.
pub fn migrate_legacy_data() -> bool {
    let Some(legacy) = legacy_user_data_dir() else { return false };
    if !legacy.is_dir() {
        return false;
    }
    let new_root = user_data_dir();
    let new_images = images_dir();
    if std::fs::create_dir_all(&new_root).is_err() {
        return false;
    }
    let mut moved = 0usize;
    let mut failed = 0usize;
    for name in ["models", "loras", "logs", "tmp"] {
        let src = legacy.join(name);
        if src.is_dir() {
            let (m, f) = merge_move_dir(&src, &new_root.join(name));
            moved += m;
            failed += f;
        }
    }
    let old_images = legacy.join("images");
    if old_images.is_dir() {
        let (m, f) = merge_move_dir(&old_images, &new_images);
        moved += m;
        failed += f;
    }
    for name in [
        "settings.json",
        "wallpaper.db",
        "wallpaper.db-wal",
        "wallpaper.db-shm",
        "runtime_state.json",
    ] {
        let src = legacy.join(name);
        if src.is_file() {
            if move_file(&src, &new_root.join(name)) {
                moved += 1;
            } else {
                failed += 1;
            }
        }
    }
    for name in ["models", "loras", "logs", "tmp", "images"] {
        let _ = std::fs::remove_dir(legacy.join(name));
    }
    let removed = std::fs::remove_dir(&legacy).is_ok();
    if moved > 0 || failed > 0 {
        tracing::info!(
            "Migrated legacy user data {} -> {} ({moved} item(s), {failed} failed, legacy dir removed: {removed})",
            legacy.display(),
            new_root.display()
        );
    }
    if failed > 0 {
        tracing::warn!(
            "Some legacy files could not be migrated from {}; they were left in place",
            legacy.display()
        );
    }
    moved > 0 || failed > 0
}

pub fn models_dir() -> PathBuf {
    user_data_dir().join("models")
}

pub fn loras_dir() -> PathBuf {
    user_data_dir().join("loras")
}

/// Configured models folder: the custom absolute path from settings when set,
/// otherwise the default `<user_data>\models`.
pub fn resolve_models_dir(user_data: &Path, settings: &Settings) -> PathBuf {
    let custom = settings.models_dir.trim();
    if custom.is_empty() {
        user_data.join("models")
    } else {
        PathBuf::from(custom)
    }
}

/// Configured LoRA folder: the custom absolute path from settings when set,
/// otherwise the default `<user_data>\loras`.
pub fn resolve_loras_dir(user_data: &Path, settings: &Settings) -> PathBuf {
    let custom = settings.loras_dir.trim();
    if custom.is_empty() {
        user_data.join("loras")
    } else {
        PathBuf::from(custom)
    }
}

/// Configured generated-images folder: the custom absolute path from settings
/// when set, otherwise the default Pictures\Wallpaper AI folder.
pub fn resolve_images_dir(settings: &Settings) -> PathBuf {
    let custom = settings.images_dir.trim();
    if custom.is_empty() {
        images_dir()
    } else {
        PathBuf::from(custom)
    }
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

/// Create all required shared and per-user output directories.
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
