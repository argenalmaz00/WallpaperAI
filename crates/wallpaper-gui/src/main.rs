#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Wallpaper AI — desktop client hosted in Microsoft Edge WebView2 via Tauri 2.
//!
//! The binary is intentionally thin. The whole interface lives in `webui/`
//! (plain HTML/CSS/ES modules bundled into the executable), polls the service
//! through the `ipc` command and uses a handful of native helpers below for
//! things a web page cannot do: file dialogs, clipboard, Explorer, the
//! frameless window and starting the background service / tray agent.
//!
//! All business logic — generation queue, scheduler, history, settings,
//! models, LoRA adapters — stays in `WallpaperAIService` and is reached over
//! the local named pipe `\\.\pipe\WallpaperAI`. Closing or hiding this window
//! asks the service to release the inference model from memory (an active
//! generation is cancelled first); the service itself keeps running.

use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

mod update;

use serde_json::json;
use tauri::{AppHandle, Manager, State};
use wallpaper_core::*;
use wallpaper_ipc::{IpcError, Request};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, POINT, WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForMultipleObjects, EVENT_MODIFY_STATE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, EnableMenuItem, GetCursorPos, GetMenuItemCount,
    GetMenuState, GetSystemMenu, HMENU, MessageBoxW, PostMessageW, SetForegroundWindow,
    TrackPopupMenuEx, MB_ICONERROR, MB_OK, MF_BYCOMMAND, MF_ENABLED, MF_GRAYED, MF_SEPARATOR,
    MF_STRING, SC_CLOSE, SC_MAXIMIZE, SC_MINIMIZE, SC_MOVE, SC_RESTORE, SC_SIZE, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, WM_NULL, WM_SYSCOMMAND,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DEFAULT_IPC_TIMEOUT_MS: u64 = 25_000;
const SHOW_FALLBACK_DELAY: Duration = Duration::from_secs(8);
/// Upper bound for the ReleaseMemory IPC when the window hides or the GUI
/// exits. The service acknowledges the queued command immediately and unloads
/// the model asynchronously, so a few seconds is plenty and an unresponsive
/// service never blocks closing the window.
const RELEASE_MEMORY_TIMEOUT: Duration = Duration::from_secs(4);

// ===========================================================================
// Shared state
// ===========================================================================

struct AppState {
    /// Mirrors `Settings::close_to_tray`; the frontend pushes changes here.
    close_to_tray: AtomicBool,
    /// Set while the app is shutting down on purpose so the close handler
    /// does not hide the window instead of exiting.
    quitting: AtomicBool,
    /// `--autostart` / `--minimized` / `--hidden`: start in the background.
    start_hidden: bool,
    /// True once the main window has been revealed for the first time.
    ready_shown: AtomicBool,
}

impl AppState {
    fn new(start_hidden: bool) -> Self {
        Self {
            close_to_tray: AtomicBool::new(true),
            quitting: AtomicBool::new(false),
            start_hidden,
            ready_shown: AtomicBool::new(false),
        }
    }
}

// ===========================================================================
// Small helpers
// ===========================================================================

fn path_string(path: PathBuf) -> String {
    path.to_string_lossy().to_string()
}

fn hidden_command(program: &str) -> Command {
    let mut command = Command::new(program);
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

fn show_fatal(title: &str, body: &str) {
    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let title = wide(title);
    let body = wide(body);
    // SAFETY: both buffers are NUL-terminated and alive for the duration of the call.
    unsafe {
        let _ = MessageBoxW(
            None,
            PCWSTR(body.as_ptr()),
            PCWSTR(title.as_ptr()),
            MB_OK | MB_ICONERROR,
        );
    }
}

/// Only one GUI instance per desktop session. A second launch asks the running
/// instance to reveal its window (tray icon / Start menu) and exits at once.
fn claim_single_instance() -> bool {
    // SAFETY: named mutex; the handle is intentionally kept for the process lifetime.
    unsafe {
        match CreateMutexW(None, false, w!("Local\\WallpaperAI.Gui")) {
            Ok(handle) => {
                if GetLastError() == ERROR_ALREADY_EXISTS {
                    let _ = OpenEventW(EVENT_MODIFY_STATE, false, w!("Local\\WallpaperAI.GuiShow"))
                        .map(|event| {
                            let _ = SetEvent(event);
                        });
                    false
                } else {
                    // HANDLE has no destructor; keeping the value is enough to
                    // hold the mutex until the process exits.
                    let _ = handle;
                    true
                }
            }
            Err(_) => true,
        }
    }
}

fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// Ask the service to unload the cached inference model from memory. The
/// request is best-effort: when the service is unavailable nothing needs to be
/// freed by it, and `timeout` only bounds the IPC round-trip.
async fn release_memory(timeout: Duration) {
    if let Err(error) =
        wallpaper_ipc::request_timeout(&Request::ReleaseMemory, timeout).await
    {
        tracing::debug!("ReleaseMemory request failed: {error}");
    }
}

/// Fire-and-forget model release for window hides where the GUI keeps running.
fn release_memory_background() {
    tauri::async_runtime::spawn(async {
        release_memory(RELEASE_MEMORY_TIMEOUT).await;
    });
}

/// Listen for "show" / "quit" requests sent by the tray agent or a second launch.
fn spawn_activation_listener(app: AppHandle) {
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
                    let result = WaitForMultipleObjects(&handles, false, u32::MAX);
                    if result == WAIT_OBJECT_0 {
                        show_main(&app);
                    } else if result.0 == WAIT_OBJECT_0.0 + 1 {
                        if let Some(state) = app.try_state::<AppState>() {
                            state.quitting.store(true, Ordering::SeqCst);
                        }
                        // Quit requested from the tray/agent: release the model
                        // memory before the GUI process exits.
                        let exit_app = app.clone();
                        tauri::async_runtime::spawn(async move {
                            release_memory(RELEASE_MEMORY_TIMEOUT).await;
                            exit_app.exit(0);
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

// ===========================================================================
// IPC bridge
// ===========================================================================

/// Single entry point for every service request. The frontend sends the JSON
/// representation of `wallpaper_ipc::Request` and receives `Response` JSON.
/// Errors are encoded as `unavailable`, `timeout`, `service:<message>`,
/// `protocol:<message>` or `invalid:<message>`.
#[tauri::command]
async fn ipc(request: serde_json::Value, timeout: Option<u64>) -> Result<serde_json::Value, String> {
    let request: Request = serde_json::from_value(request).map_err(|e| format!("invalid:{e}"))?;
    let timeout = Duration::from_millis(
        timeout
            .unwrap_or(DEFAULT_IPC_TIMEOUT_MS)
            .clamp(1_000, 3_600_000),
    );
    let result = wallpaper_ipc::request_timeout(&request, timeout).await;

    match result {
        Ok(response) => serde_json::to_value(&response).map_err(|e| format!("protocol:{e}")),
        Err(IpcError::Service(message)) => Err(format!("service:{message}")),
        Err(IpcError::Unavailable(_)) | Err(IpcError::Io(_)) => Err("unavailable".into()),
        Err(IpcError::Timeout) => Err("timeout".into()),
        Err(IpcError::Protocol(message)) => Err(format!("protocol:{message}")),
    }
}

// ===========================================================================
// Application / window commands
// ===========================================================================

#[tauri::command]
fn bootstrap(state: State<'_, AppState>) -> serde_json::Value {
    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "serviceName": SERVICE_NAME,
        "appHome": path_string(app_home()),
        "exeDir": path_string(exe_dir()),
        "dataDir": path_string(user_data_dir()),
        "modelsDir": path_string(models_dir()),
        "lorasDir": path_string(loras_dir()),
        "imagesDir": path_string(images_dir()),
        "logsDir": path_string(user_logs_dir()),
        "programDataDir": path_string(program_data_dir()),
        "startHidden": state.start_hidden,
        "closeToTray": state.close_to_tray.load(Ordering::SeqCst),
    })
}

/// Called by the frontend once the first screen is ready. The window is created
/// hidden so WebView2 never flashes an empty white frame.
#[tauri::command]
fn app_ready(app: AppHandle, state: State<'_, AppState>) {
    if state.start_hidden {
        return;
    }
    if state.ready_shown.swap(true, Ordering::SeqCst) {
        return;
    }
    show_main(&app);
}

#[tauri::command]
async fn quit_app(app: AppHandle) {
    // Tauri async commands with borrowed `State` must return a Result; fetch
    // the managed state from the handle instead.
    if let Some(state) = app.try_state::<AppState>() {
        state.quitting.store(true, Ordering::SeqCst);
    }
    // Closing the GUI frees the inference model memory before exiting.
    release_memory(RELEASE_MEMORY_TIMEOUT).await;
    app.exit(0);
}

#[tauri::command]
fn set_close_to_tray(enabled: bool, state: State<'_, AppState>) {
    state.close_to_tray.store(enabled, Ordering::SeqCst);
}

#[tauri::command]
fn window_action(app: AppHandle, action: String) -> Result<serde_json::Value, String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "main window is not available".to_string())?;
    match action.as_str() {
        "minimize" => window.minimize().map_err(|e| e.to_string())?,
        "maximize" => {
            if window.is_maximized().map_err(|e| e.to_string())? {
                window.unmaximize().map_err(|e| e.to_string())?;
            } else {
                window.maximize().map_err(|e| e.to_string())?;
            }
        }
        "start_drag" => window.start_dragging().map_err(|e| e.to_string())?,
        "hide" => {
            window.hide().map_err(|e| e.to_string())?;
            // The window is hidden/closed from the UI: free the model memory.
            release_memory_background();
        }
        "show" => {
            window.show().map_err(|e| e.to_string())?;
            let _ = window.unminimize();
            let _ = window.set_focus();
        }
        "close" => {
            // `window.close()` emits CloseRequested, which handles hide-to-tray
            // vs. real exit and also releases the model memory. Start the
            // release here as well so it is already on its way even if the
            // close handler decides to exit immediately.
            release_memory_background();
            window.close().map_err(|e| e.to_string())?;
        }
        "state" => {}
        other => return Err(format!("unknown window action: {other}")),
    }
    let maximized = window.is_maximized().unwrap_or(false);
    Ok(json!({ "maximized": maximized }))
}

/// Fallback popup menu for the rare case where Windows does not expose a system
/// menu for the frameless window. Item IDs match the standard `SC_*` commands
/// so the dispatch below is shared with the regular system menu.
fn create_system_menu_fallback(maximized: bool) -> Result<HMENU, String> {
    // SAFETY: the menu handle is created here and only used locally.
    unsafe {
        let menu = CreatePopupMenu().map_err(|e| e.to_string())?;
        let item_flags = |enabled: bool| MF_STRING | if enabled { MF_ENABLED } else { MF_GRAYED };
        let result = (|| -> Result<(), String> {
            AppendMenuW(menu, item_flags(maximized), SC_RESTORE as usize, w!("&Restore"))
                .map_err(|e| e.to_string())?;
            AppendMenuW(menu, item_flags(!maximized), SC_MOVE as usize, w!("&Move"))
                .map_err(|e| e.to_string())?;
            AppendMenuW(menu, item_flags(!maximized), SC_SIZE as usize, w!("&Size"))
                .map_err(|e| e.to_string())?;
            AppendMenuW(menu, item_flags(true), SC_MINIMIZE as usize, w!("Mi&nimize"))
                .map_err(|e| e.to_string())?;
            AppendMenuW(menu, item_flags(!maximized), SC_MAXIMIZE as usize, w!("Ma&ximize"))
                .map_err(|e| e.to_string())?;
            AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()).map_err(|e| e.to_string())?;
            AppendMenuW(menu, item_flags(true), SC_CLOSE as usize, w!("&Close\tAlt+F4"))
                .map_err(|e| e.to_string())?;
            Ok(())
        })();
        if let Err(error) = result {
            let _ = DestroyMenu(menu);
            return Err(error);
        }
        Ok(menu)
    }
}

/// Pops up the standard Windows window menu (Restore, Move, Size, Minimize,
/// Maximize, Close) at the cursor for the custom frameless titlebar. The window
/// is still created with `WS_SYSMENU`, so `GetSystemMenu` provides the regular
/// OS-localized menu; the popup fallback is built only if that menu is empty.
#[tauri::command]
fn show_system_menu(app: AppHandle) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "main window is not available".to_string())?;
    let hwnd = window.hwnd().map_err(|e| e.to_string())?;
    let hwnd = HWND(hwnd.0 as *mut c_void);
    let maximized = window.is_maximized().unwrap_or(false);

    // SAFETY: `hwnd` belongs to the live main window, and this synchronous
    // command runs on the UI thread that owns it.
    unsafe {
        let system_menu = GetSystemMenu(hwnd, false);
        let has_system_menu = !system_menu.is_invalid()
            && GetMenuItemCount(Some(system_menu)) > 0
            && GetMenuState(system_menu, SC_CLOSE, MF_BYCOMMAND) != u32::MAX;
        let fallback_menu = if has_system_menu {
            None
        } else {
            Some(create_system_menu_fallback(maximized)?)
        };
        let menu = if has_system_menu {
            system_menu
        } else {
            fallback_menu.unwrap_or_default()
        };

        if has_system_menu {
            for (command, enabled) in [
                (SC_RESTORE, maximized),
                (SC_MOVE, !maximized),
                (SC_SIZE, !maximized),
                (SC_MINIMIZE, true),
                (SC_MAXIMIZE, !maximized),
                (SC_CLOSE, true),
            ] {
                let flags = MF_BYCOMMAND | if enabled { MF_ENABLED } else { MF_GRAYED };
                let _ = EnableMenuItem(menu, command, flags);
            }
        }

        let result = (|| -> Result<u32, String> {
            let mut cursor = POINT { x: 0, y: 0 };
            GetCursorPos(&mut cursor).map_err(|e| e.to_string())?;
            let _ = SetForegroundWindow(hwnd);
            let command = TrackPopupMenuEx(
                menu,
                (TPM_RIGHTBUTTON | TPM_RETURNCMD).0,
                cursor.x,
                cursor.y,
                hwnd,
                None,
            );
            // Dismiss the menu reliably when the click lands outside of it.
            let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            Ok(command.0 as u32)
        })();

        if fallback_menu.is_some() {
            let _ = DestroyMenu(menu);
        }
        let command = result?;

        match command {
            SC_CLOSE => {
                // Same path as the titlebar close button: emit CloseRequested
                // so close-to-tray and memory release keep working.
                release_memory_background();
                let _ = window.close();
            }
            SC_RESTORE | SC_MOVE | SC_SIZE | SC_MINIMIZE | SC_MAXIMIZE => {
                let _ = PostMessageW(
                    Some(hwnd),
                    WM_SYSCOMMAND,
                    WPARAM(command as usize),
                    LPARAM(0),
                );
            }
            _ => {}
        }
    }
    Ok(())
}

// ===========================================================================
// Service / user agent helpers
// ===========================================================================

/// Returns `{ installed, running }` by asking Service Control Manager.
/// Works for console runs where the service is not installed at all.
#[tauri::command]
async fn service_state() -> serde_json::Value {
    let result = tauri::async_runtime::spawn_blocking(|| {
        hidden_command("sc.exe")
            .args(["query", SERVICE_NAME])
            .output()
    })
    .await;

    match result {
        Ok(Ok(output)) => {
            let stdout = String::from_utf8_lossy(&output.stdout).to_uppercase();
            let installed = output.status.success();
            let running = installed && stdout.contains("RUNNING");
            json!({ "installed": installed, "running": running })
        }
        _ => json!({ "installed": false, "running": false }),
    }
}

const ERROR_SERVICE_ALREADY_RUNNING: i32 = 1056;

/// Whether `sc start` output means the service is running (started now or
/// already running). `sc.exe` messages are localized, so the numeric exit
/// code is checked first; the text checks cover console variants and
/// successful starts that report `STATE : 4 RUNNING`.
fn sc_start_says_running(output: &std::process::Output) -> bool {
    if output.status.success() || output.status.code() == Some(ERROR_SERVICE_ALREADY_RUNNING) {
        return true;
    }
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
    .to_ascii_lowercase();
    text.contains("already been started")
        || text.contains("already started")
        || (text.contains("running") && !text.contains("not running"))
}

fn sc_failure_message(output: &std::process::Output) -> String {
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let message = if !stderr.is_empty() { stderr } else { stdout };
    if message.is_empty() {
        format!("sc.exe exited with {}", output.status)
    } else {
        message
    }
}

fn find_service_exe() -> Option<PathBuf> {
    for candidate in [
        exe_dir().join("WallpaperAIService.exe"),
        app_home().join("WallpaperAIService.exe"),
    ] {
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Launches `WallpaperAIService.exe --console` in the background without a
/// console window (fallback when the Windows service cannot be started via
/// SCM, for example in portable/uninstalled setups).
fn launch_console_service() -> Result<(), String> {
    let exe = find_service_exe().ok_or_else(|| {
        "WallpaperAIService.exe was not found in the application or install folder".to_string()
    })?;
    let cwd = exe
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(app_home);
    match hidden_command(&exe.to_string_lossy())
        .arg("--console")
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => {
            let pid = child.id();
            tracing::info!("Started WallpaperAIService.exe --console (pid {pid})");
            Ok(())
        }
        Err(e) => Err(format!("failed to launch {}: {e}", exe.display())),
    }
}

#[tauri::command]
async fn start_service() -> Result<(), String> {
    let sc_output = tauri::async_runtime::spawn_blocking(|| {
        hidden_command("sc.exe")
            .args(["start", SERVICE_NAME])
            .output()
    })
    .await;

    let sc_error = match sc_output {
        Ok(Ok(output)) => {
            if sc_start_says_running(&output) {
                return Ok(());
            }
            sc_failure_message(&output)
        }
        Ok(Err(e)) => format!("failed to run sc.exe: {e}"),
        Err(e) => format!("failed to run sc.exe: {e}"),
    };

    // The Windows service is not installed or could not be started. If a
    // service process already answers on the control pipe (installed, console
    // or still loading -- Ping is answered even during initialization), treat
    // it as running instead of launching a duplicate console instance.
    if wallpaper_ipc::request_timeout(&Request::Ping, Duration::from_millis(500))
        .await
        .is_ok()
    {
        return Ok(());
    }

    match launch_console_service() {
        Ok(()) => Ok(()),
        Err(fallback_error) => Err(format!(
            "Could not start {SERVICE_NAME} via Service Control Manager ({sc_error}); \
             console fallback failed: {fallback_error}"
        )),
    }
}

fn find_user_agent() -> Option<PathBuf> {
    let local = exe_dir().join("WallpaperAIUserAgent.exe");
    if local.is_file() {
        return Some(local);
    }
    let home = app_home().join("WallpaperAIUserAgent.exe");
    if home.is_file() {
        return Some(home);
    }
    None
}

/// Starts `WallpaperAIUserAgent.exe` (tray icon, wallpaper application, native
/// notifications) when it is not running yet. Returns its PID.
#[tauri::command]
fn ensure_agent() -> Option<u32> {
    let exe = find_user_agent()?;
    match hidden_command(&exe.to_string_lossy())
        .current_dir(app_home())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => {
            let pid = child.id();
            tracing::info!("Started WallpaperAIUserAgent.exe (pid {pid})");
            Some(pid)
        }
        Err(e) => {
            tracing::warn!("Failed to start WallpaperAIUserAgent.exe: {e}");
            None
        }
    }
}

// ===========================================================================
// Native dialogs, clipboard, Explorer
// ===========================================================================

/// Opens the native file picker. `kind` selects the extension filter:
/// `model`, `lora`, `vae`, `image` or `any` (for example audio/anything else).
#[tauri::command]
fn pick_file(kind: String, multiple: bool, title: Option<String>) -> Vec<String> {
    let mut dialog = rfd::FileDialog::new();
    if let Some(title) = title.filter(|t| !t.trim().is_empty()) {
        dialog = dialog.set_title(title);
    }
    dialog = match kind.as_str() {
        "model" => dialog.add_filter(
            "Image models (*.gguf, *.safetensors, *.ckpt, *.bin)",
            &["gguf", "safetensors", "ckpt", "bin"],
        ),
        "lora" => dialog.add_filter(
            "LoRA adapters (*.safetensors, *.ckpt, *.pt, *.pth, *.gguf, *.bin)",
            &["safetensors", "ckpt", "pt", "pth", "gguf", "bin"],
        ),
        "vae" => dialog.add_filter(
            "VAE weights (*.safetensors, *.ckpt, *.pt, *.pth, *.gguf, *.bin)",
            &["safetensors", "ckpt", "pt", "pth", "gguf", "bin"],
        ),
        "image" => dialog.add_filter(
            "Images (*.png, *.jpg, *.jpeg, *.webp, *.bmp)",
            &["png", "jpg", "jpeg", "webp", "bmp"],
        ),
        _ => dialog,
    };

    let picked = if multiple {
        dialog.pick_files().unwrap_or_default()
    } else {
        dialog.pick_file().map(|p| vec![p]).unwrap_or_default()
    };
    picked
        .into_iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect()
}

/// Opens the native folder picker. Returns the selected folder path, or
/// `None` when the user cancelled.
#[tauri::command]
fn pick_folder(title: Option<String>) -> Option<String> {
    let mut dialog = rfd::FileDialog::new();
    if let Some(title) = title.filter(|t| !t.trim().is_empty()) {
        dialog = dialog.set_title(title);
    }
    dialog.pick_folder().map(|p| p.to_string_lossy().to_string())
}

/// Shows the native Save dialog and copies `source` to the chosen path.
/// Returns the destination path, or `None` when the user cancelled.
#[tauri::command]
fn save_image(source: String, suggested: String, title: Option<String>) -> Result<Option<String>, String> {
    let src = PathBuf::from(&source);
    if !src.is_file() {
        return Err("missing".into());
    }
    let name = if suggested.trim().is_empty() {
        src.file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "wallpaperai.png".into())
    } else {
        suggested
    };

    let mut dialog = rfd::FileDialog::new()
        .set_file_name(&name)
        .add_filter("PNG image", &["png"])
        .add_filter("JPEG image", &["jpg", "jpeg"]);
    if let Some(title) = title.filter(|t| !t.trim().is_empty()) {
        dialog = dialog.set_title(title);
    }
    let Some(mut dest) = dialog.save_file() else {
        return Ok(None);
    };
    if dest.extension().map_or(true, |e| e.is_empty()) {
        dest.set_extension("png");
    }
    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    std::fs::copy(&src, &dest).map_err(|e| e.to_string())?;
    Ok(Some(dest.to_string_lossy().to_string()))
}

#[tauri::command]
fn copy_text(text: String) -> Result<(), String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    clipboard.set_text(text).map_err(|e| e.to_string())
}

#[tauri::command]
fn copy_image(path: String) -> Result<(), String> {
    let img = image::open(&path).map_err(|e| e.to_string())?;
    let rgba = img.to_rgba8();
    let (width, height) = (rgba.width() as usize, rgba.height() as usize);
    let data = arboard::ImageData {
        width,
        height,
        bytes: std::borrow::Cow::Owned(rgba.into_raw()),
    };
    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    clipboard.set_image(data).map_err(|e| e.to_string())
}

/// Opens a folder in Explorer, or reveals a file with `/select,`.
#[tauri::command]
fn open_path(path: String, reveal: bool) -> Result<(), String> {
    let path = PathBuf::from(path);
    if reveal && path.is_file() {
        let mut command = Command::new("explorer.exe");
        command.raw_arg(format!("/select,\"{}\"", path.to_string_lossy()));
        command.spawn().map(|_| ()).map_err(|e| e.to_string())
    } else {
        let dir = if path.is_dir() {
            path.clone()
        } else {
            path.parent().map(|p| p.to_path_buf()).unwrap_or(path.clone())
        };
        if !dir.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(&dir);
        }
        Command::new("explorer.exe")
            .arg(&dir)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

// ===========================================================================
// Local image protocol: http://wallpaper.localhost/<hex-encoded path>
// ===========================================================================

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn decode_hex_path(hex: &str) -> Option<String> {
    if hex.is_empty() || hex.len() % 2 != 0 {
        return None;
    }
    let bytes = hex.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        out.push((hex_value(pair[0])? << 4) | hex_value(pair[1])?);
    }
    String::from_utf8(out).ok()
}

fn image_mime(path: &std::path::Path) -> Option<&'static str> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())?;
    match ext.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "bmp" => Some("image/bmp"),
        "gif" => Some("image/gif"),
        _ => None,
    }
}

fn protocol_response(
    status: u16,
    mime: &str,
    cache: &str,
    body: Vec<u8>,
) -> http::Response<Vec<u8>> {
    http::Response::builder()
        .status(status)
        .header(http::header::CONTENT_TYPE, mime)
        .header(http::header::CACHE_CONTROL, cache)
        .header(http::header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .body(body)
        .unwrap_or_else(|_| http::Response::new(Vec::new()))
}

/// `?w=<px>`: downscaled JPEG preview used by the gallery and recent strip.
/// The WebView2 HTTP cache keeps these responses for a day, so thumbnails are
/// decoded only once per file and width.
fn render_thumbnail(path: &std::path::Path, max_side: u32) -> Option<Vec<u8>> {
    let image = image::open(path).ok()?;
    let thumb = image.thumbnail(max_side, max_side);
    let mut buffer = Vec::new();
    let mut cursor = std::io::Cursor::new(&mut buffer);
    thumb.write_to(&mut cursor, image::ImageFormat::Jpeg).ok()?;
    Some(buffer)
}

fn requested_thumb_width(query: Option<&str>) -> Option<u32> {
    let query = query?;
    for pair in query.split('&') {
        let mut parts = pair.splitn(2, '=');
        if parts.next() == Some("w") {
            if let Some(value) = parts.next() {
                if let Ok(width) = value.parse::<u32>() {
                    return Some(width.clamp(64, 2048));
                }
            }
        }
    }
    None
}

fn handle_image_request(request: http::Request<Vec<u8>>) -> http::Response<Vec<u8>> {
    let hex = request.uri().path().trim_start_matches('/');
    let Some(decoded) = decode_hex_path(hex) else {
        return protocol_response(400, "text/plain; charset=utf-8", "no-store", b"bad request".to_vec());
    };
    let path = PathBuf::from(decoded);
    let Some(mime) = image_mime(&path) else {
        return protocol_response(403, "text/plain; charset=utf-8", "no-store", b"forbidden".to_vec());
    };
    if let Some(width) = requested_thumb_width(request.uri().query()) {
        return match render_thumbnail(&path, width) {
            Some(bytes) => protocol_response(200, "image/jpeg", "public, max-age=86400", bytes),
            None => protocol_response(404, "text/plain; charset=utf-8", "no-store", b"not found".to_vec()),
        };
    }
    match std::fs::read(&path) {
        Ok(bytes) => protocol_response(200, mime, "no-cache", bytes),
        Err(_) => protocol_response(404, "text/plain; charset=utf-8", "no-store", b"not found".to_vec()),
    }
}

// ===========================================================================
// Entry point
// ===========================================================================

fn main() {
    // `--autostart` / `--minimized` / `--hidden` (registered for every user at
    // sign-in): stay in the background; a tray click or a second launch shows
    // the window through the GuiShow event.
    let start_hidden = std::env::args().any(|arg| {
        arg == "--autostart" || arg == "--minimized" || arg == "--hidden"
    });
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

    let builder = tauri::Builder::default()
        .register_uri_scheme_protocol("wallpaper", |_ctx, request| {
            handle_image_request(request)
        })
        .invoke_handler(tauri::generate_handler![
            ipc,
            bootstrap,
            app_ready,
            quit_app,
            set_close_to_tray,
            window_action,
            show_system_menu,
            service_state,
            start_service,
            ensure_agent,
            pick_file,
            pick_folder,
            save_image,
            copy_text,
            copy_image,
            open_path,
            update::update_status,
            update::update_check,
            update::update_download,
            update::update_cancel_download,
            update::update_discard,
            update::update_install,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            app.manage(AppState::new(start_hidden));
            app.manage(update::UpdateManager::new());

            // Reveal the window even if the frontend fails before calling
            // `app_ready` (for example, a script error on an old WebView2).
            if !start_hidden {
                let fallback = handle.clone();
                std::thread::Builder::new()
                    .name("wallpaper-gui-reveal".into())
                    .spawn(move || {
                        std::thread::sleep(SHOW_FALLBACK_DELAY);
                        if let Some(state) = fallback.try_state::<AppState>() {
                            if !state.ready_shown.swap(true, Ordering::SeqCst) {
                                show_main(&fallback);
                            }
                        }
                    })
                    .ok();
            }

            spawn_activation_listener(handle);
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() != "main" {
                    return;
                }
                let Some(state) = window.app_handle().try_state::<AppState>() else {
                    return;
                };
                let hide = state.close_to_tray.load(Ordering::SeqCst)
                    && !state.quitting.load(Ordering::SeqCst);
                if hide {
                    // Close-to-tray: hide the window (the GUI keeps running),
                    // but still unload the inference model immediately.
                    api.prevent_close();
                    let _ = window.hide();
                    release_memory_background();
                } else {
                    // Real close: keep the event loop alive just long enough to
                    // deliver ReleaseMemory to the service, then exit. The
                    // `quitting` flag guard prevents a close loop if another
                    // close request arrives while the release is in flight.
                    api.prevent_close();
                    if state.quitting.swap(true, Ordering::SeqCst) {
                        return;
                    }
                    let _ = window.hide();
                    let app = window.app_handle().clone();
                    tauri::async_runtime::spawn(async move {
                        release_memory(RELEASE_MEMORY_TIMEOUT).await;
                        app.exit(0);
                    });
                }
            }
        });

    if let Err(error) = builder.run(tauri::generate_context!()) {
        let message = format!(
            "Wallpaper AI не удалось запустить интерфейс.\n\n{error}\n\n\
             Убедитесь, что установлен компонент Microsoft Edge WebView2 Runtime \
             (входит в Windows 11 и обновляется вместе с Microsoft Edge; \
             для Windows 10 скачайте его с https://developer.microsoft.com/microsoft-edge/webview2/)."
        );
        tracing::error!("{message}");
        show_fatal("Wallpaper AI", &message);
        std::process::exit(1);
    }
}
