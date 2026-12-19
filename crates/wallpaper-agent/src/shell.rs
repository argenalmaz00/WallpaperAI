//! Desktop-session integration: wallpaper applying through `IDesktopWallpaper`
//! with a `SystemParametersInfoW` fallback, monitor enumeration and tray
//! notifications through `Shell_NotifyIconW`.

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicI32, Ordering};
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HINSTANCE, HWND, LPARAM, POINT, RECT,
};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcessId, OpenEventW, SetEvent, EVENT_MODIFY_STATE,
};
use windows::Win32::UI::Shell::{
    DesktopWallpaper, IDesktopWallpaper, Shell_NotifyIconW, DESKTOP_WALLPAPER_POSITION, NIF_ICON,
    NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
    DispatchMessageW, GetCursorPos, GetSystemMetrics, LoadIconW, PeekMessageW, PostMessageW,
    RegisterClassW, SetForegroundWindow, SystemParametersInfoW, TrackPopupMenuEx, TranslateMessage,
    HICON, IDI_APPLICATION, MF_STRING, MSG, PM_REMOVE, SM_CXSCREEN, SM_CYSCREEN, SPIF_SENDCHANGE,
    SPIF_UPDATEINIFILE, SPI_SETDESKWALLPAPER, TPM_RETURNCMD, TPM_RIGHTBUTTON, WINDOW_EX_STYLE,
    WINDOW_STYLE, WM_CONTEXTMENU, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WNDCLASSW,
};
use wallpaper_core::{paths, MonitorInfo, WallpaperActionKind};

/// Tray context-menu command identifiers.
const CMD_OPEN: usize = 100;
const CMD_GENERATE: usize = 101;
const CMD_GENERATE_QUIET: usize = 102;
const CMD_EXIT: usize = 103;

/// Set by the tray window procedure when the user clicks the icon or picks a
/// menu item; consumed by the agent's polling loop on the same thread.
static PENDING_ACTION: AtomicI32 = AtomicI32::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAction {
    OpenGui,
    Generate,
    GenerateQuiet,
    Exit,
}

/// Returns the menu command chosen since the last call, if any.
pub fn take_tray_action() -> Option<TrayAction> {
    match PENDING_ACTION.swap(0, Ordering::SeqCst) {
        x if x == CMD_OPEN as i32 => Some(TrayAction::OpenGui),
        x if x == CMD_GENERATE as i32 => Some(TrayAction::Generate),
        x if x == CMD_GENERATE_QUIET as i32 => Some(TrayAction::GenerateQuiet),
        x if x == CMD_EXIT as i32 => Some(TrayAction::Exit),
        _ => None,
    }
}

/// Process pending window messages. The agent's tokio loop runs on the same
/// thread that owns the tray window, so pumping messages here is enough for
/// menu clicks, double-clicks and Explorer's `TaskbarCreated` notifications.
pub fn pump_messages() {
    // SAFETY: standard non-blocking Win32 message pump for this thread.
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Show the tray context menu at the cursor and record the selection.
unsafe fn show_tray_menu(hwnd: HWND) {
    let Ok(menu) = CreatePopupMenu() else { return };
    let add = |id: usize, label: &str| {
        let wlabel = wide(label);
        let _ = AppendMenuW(menu, MF_STRING, id, PCWSTR(wlabel.as_ptr()));
    };
    // Exactly the three requested entries: Generate, Generate quiet, Exit.
    add(CMD_GENERATE, "Generate");
    add(CMD_GENERATE_QUIET, "Generate quiet");
    add(CMD_EXIT, "Exit");

    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    // Required so the menu closes when the user clicks elsewhere.
    let _ = SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenuEx(
        menu,
        TPM_RETURNCMD.0 | TPM_RIGHTBUTTON.0,
        pt.x,
        pt.y,
        hwnd,
        None,
    );
    let _ = DestroyMenu(menu);
    let _ = PostMessageW(Some(hwnd), WM_NULL, Default::default(), Default::default());
    if cmd.0 != 0 {
        PENDING_ACTION.store(cmd.0 as i32, Ordering::SeqCst);
    }
}

/// Ask the running GUI to show its window. The GUI creates the event at
/// startup; if no GUI is running this simply returns false.
pub fn signal_gui_show() -> bool {
    signal_event("Local\\WallpaperAI.GuiShow")
}

/// Ask the running GUI to exit.
pub fn signal_gui_quit() -> bool {
    signal_event("Local\\WallpaperAI.GuiQuit")
}

fn signal_event(name: &str) -> bool {
    let wname = wide(name);
    // SAFETY: event name is a valid NUL terminated string; handle is closed.
    unsafe {
        match OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(wname.as_ptr())) {
            Ok(h) => {
                let ok = SetEvent(h).is_ok();
                let _ = CloseHandle(h);
                ok
            }
            Err(_) => false,
        }
    }
}

/// Start `WallpaperAI.exe` from the installation directory.
pub fn launch_gui() -> Result<(), String> {
    let candidates = [
        paths::app_home().join("WallpaperAI.exe"),
        paths::exe_dir().join("WallpaperAI.exe"),
    ];
    let Some(exe) = candidates.into_iter().find(|p| p.is_file()) else {
        return Err("WallpaperAI.exe was not found next to the agent".into());
    };
    std::process::Command::new(&exe)
        .current_dir(paths::app_home())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("could not start {}: {e}", exe.display()))
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Take ownership of a COM-allocated string returned by `IDesktopWallpaper`.
unsafe fn pwstr_take(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    let s = p.to_string().unwrap_or_default();
    CoTaskMemFree(Some(p.0 as *const c_void));
    s
}

fn copy_wide(s: &str, buf: &mut [u16]) {
    buf.fill(0);
    for (dst, ch) in buf.iter_mut().zip(s.encode_utf16()) {
        *dst = ch;
    }
}

fn position_from_fit(fit: &str) -> DESKTOP_WALLPAPER_POSITION {
    match fit {
        "center" => DESKTOP_WALLPAPER_POSITION(0),
        "tile" => DESKTOP_WALLPAPER_POSITION(1),
        "stretch" => DESKTOP_WALLPAPER_POSITION(2),
        "fit" => DESKTOP_WALLPAPER_POSITION(3),
        "span" => DESKTOP_WALLPAPER_POSITION(5),
        _ => DESKTOP_WALLPAPER_POSITION(4), // fill
    }
}

fn style_for_fit(fit: &str) -> (&'static str, &'static str) {
    // (WallpaperStyle, TileWallpaper) registry values for the SPI fallback.
    match fit {
        "center" => ("0", "0"),
        "tile" => ("0", "1"),
        "stretch" => ("2", "0"),
        "fit" => ("6", "0"),
        "span" => ("22", "0"),
        _ => ("10", "0"),
    }
}

pub struct Shell {
    dwp: Option<IDesktopWallpaper>,
    hwnd: isize,
    tray_added: std::cell::Cell<bool>,
    tray_icon: HICON,
    own_icon: bool,
}

impl Shell {
    pub fn new() -> Self {
        // Own icon first; fall back to the generic application icon only if
        // GDI icon creation fails.
        let (tray_icon, own_icon) = match crate::icon::create_tray_icon() {
            Some(h) => (h, true),
            None => (unsafe { LoadIconW(None, IDI_APPLICATION).unwrap_or_default() }, false),
        };
        let mut shell = Self {
            dwp: None,
            hwnd: 0,
            tray_added: std::cell::Cell::new(false),
            tray_icon,
            own_icon,
        };
        // SAFETY: standard COM initialization on the agent's UI thread.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            match CoCreateInstance::<_, IDesktopWallpaper>(&DesktopWallpaper, None, CLSCTX_ALL) {
                Ok(dwp) => shell.dwp = Some(dwp),
                Err(e) => tracing::warn!("IDesktopWallpaper unavailable ({e}); will use SystemParametersInfoW"),
            }
        }
        shell.create_tray();
        shell
    }

    fn create_tray(&mut self) {
        // SAFETY: window class / message-only hidden window for Shell_NotifyIconW.
        unsafe {
            let hinstance = match GetModuleHandleW(None) {
                Ok(h) => HINSTANCE(h.0),
                Err(_) => return,
            };
            let class = w!("WallpaperAIAgentTrayWnd");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(tray_wnd_proc),
                hInstance: hinstance,
                lpszClassName: class,
                ..Default::default()
            };
            RegisterClassW(&wc);
            let hwnd = match CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class,
                w!("Wallpaper AI Agent"),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                None,
                None,
                Some(hinstance),
                None,
            ) {
                Ok(h) => h,
                Err(_) => return,
            };
            self.hwnd = hwnd.0 as isize;
            let mut nid = NOTIFYICONDATAW::default();
            nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = hwnd;
            nid.uID = 1;
            nid.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE;
            nid.uCallbackMessage = 0x8001;
            nid.hIcon = self.tray_icon;
            copy_wide("Wallpaper AI", &mut nid.szTip);
            if Shell_NotifyIconW(NIM_ADD, &nid).as_bool() {
                self.tray_added.set(true);
            }
        }
    }

    pub fn notify(&self, title: &str, body: &str) {
        if self.hwnd == 0 {
            return;
        }
        // SAFETY: struct fully initialized below before the API call.
        unsafe {
            let mut nid = NOTIFYICONDATAW::default();
            nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = HWND(self.hwnd as *mut c_void);
            nid.uID = 1;
            nid.uFlags = NIF_INFO;
            nid.dwInfoFlags = NIIF_INFO;
            copy_wide(title, &mut nid.szInfoTitle);
            copy_wide(body, &mut nid.szInfo);
            if !self.tray_added.get() {
                nid.uFlags = NIF_INFO | NIF_ICON | NIF_TIP | NIF_MESSAGE;
                nid.hIcon = self.tray_icon;
                copy_wide("Wallpaper AI", &mut nid.szTip);
                if Shell_NotifyIconW(NIM_ADD, &nid).as_bool() {
                    self.tray_added.set(true);
                }
            } else {
                let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
            }
        }
    }

    pub fn shutdown(&self) {
        if self.tray_added.get() && self.hwnd != 0 {
            // SAFETY: removing the icon we added.
            unsafe {
                let mut nid = NOTIFYICONDATAW::default();
                nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
                nid.hWnd = HWND(self.hwnd as *mut c_void);
                nid.uID = 1;
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
        }
        if self.own_icon && !self.tray_icon.is_invalid() {
            unsafe {
                let _ = DestroyIcon(self.tray_icon);
            }
        }
    }

    pub fn enumerate_monitors(&self) -> Vec<MonitorInfo> {
        let mut out = Vec::new();
        if let Some(dwp) = &self.dwp {
            // SAFETY: COM calls on a valid interface pointer.
            unsafe {
                if let Ok(count) = dwp.GetMonitorDevicePathCount() {
                    let cx = GetSystemMetrics(SM_CXSCREEN);
                    let cy = GetSystemMetrics(SM_CYSCREEN);
                    for i in 0..count {
                        let Ok(id_ptr) = dwp.GetMonitorDevicePathAt(i) else { continue };
                        let id = pwstr_take(id_ptr);
                        if id.is_empty() {
                            continue;
                        }
                        let wid = wide(&id);
                        let rect = dwp
                            .GetMonitorRECT(PCWSTR(wid.as_ptr()))
                            .unwrap_or(RECT {
                                left: 0,
                                top: 0,
                                right: cx,
                                bottom: cy,
                            });
                        let w = rect.right - rect.left;
                        let h = rect.bottom - rect.top;
                        out.push(MonitorInfo {
                            id,
                            name: format!("Display {} ({}x{})", i + 1, w, h),
                            width: w,
                            height: h,
                            primary: rect.left == 0 && rect.top == 0,
                        });
                    }
                }
            }
        }
        if out.is_empty() {
            out = enumerate_with_gdi();
        }
        out
    }

    /// Apply `path` to one monitor (empty id = all monitors). Returns the
    /// previous wallpaper paths per monitor device id.
    pub fn apply(
        &self,
        path: &str,
        monitor_id: &str,
        fit: &str,
    ) -> Result<BTreeMap<String, String>, String> {
        if !std::path::Path::new(path).is_file() {
            return Err(format!("Wallpaper file does not exist: {path}"));
        }
        let mut previous = BTreeMap::new();
        if let Some(dwp) = &self.dwp {
            // Capture current wallpapers so "Restore previous" works.
            // SAFETY: COM interface calls, all strings live for the call.
            unsafe {
                if let Ok(count) = dwp.GetMonitorDevicePathCount() {
                    for i in 0..count {
                        let Ok(id_ptr) = dwp.GetMonitorDevicePathAt(i) else { continue };
                        let id = pwstr_take(id_ptr);
                        if id.is_empty() {
                            continue;
                        }
                        let wid = wide(&id);
                        if let Ok(old_ptr) = dwp.GetWallpaper(PCWSTR(wid.as_ptr())) {
                            let old = pwstr_take(old_ptr);
                            if !old.is_empty() {
                                previous.insert(id, old);
                            }
                        }
                    }
                }
            }
            let wpath = wide(path);
            let wmon = wide(monitor_id);
            let mon = if monitor_id.is_empty() {
                PCWSTR::null()
            } else {
                PCWSTR(wmon.as_ptr())
            };
            // SAFETY: valid interface, NUL terminated strings.
            let res = unsafe { dwp.SetWallpaper(mon, PCWSTR(wpath.as_ptr())) };
            match res {
                Ok(()) => {
                    // SAFETY: valid interface.
                    unsafe {
                        let _ = dwp.SetPosition(position_from_fit(fit));
                    }
                    return Ok(previous);
                }
                Err(e) => {
                    tracing::warn!("IDesktopWallpaper.SetWallpaper failed ({e}); trying SystemParametersInfoW");
                }
            }
        }
        if !monitor_id.is_empty() {
            return Err(
                "Per-monitor wallpaper requires IDesktopWallpaper, which is unavailable in this session".into(),
            );
        }
        fallback_apply(path, fit)?;
        Ok(previous)
    }

    pub fn restore(&self, paths: &BTreeMap<String, String>, fit: &str) -> Result<(), String> {
        if paths.is_empty() {
            return Ok(());
        }
        let mut last_error = String::new();
        if let Some(dwp) = &self.dwp {
            for (monitor, path) in paths {
                if path.is_empty() || !std::path::Path::new(path).is_file() {
                    continue;
                }
                let wmon = wide(monitor);
                let wpath = wide(path);
                // SAFETY: valid interface, NUL terminated strings.
                if let Err(e) = unsafe { dwp.SetWallpaper(PCWSTR(wmon.as_ptr()), PCWSTR(wpath.as_ptr())) } {
                    last_error = e.to_string();
                }
            }
            // SAFETY: valid interface.
            unsafe {
                let _ = dwp.SetPosition(position_from_fit(fit));
            }
            if last_error.is_empty() {
                return Ok(());
            }
        }
        // Fallback: apply the primary monitor's previous wallpaper globally.
        if let Some((_, path)) = paths.iter().find(|(_, p)| !p.is_empty() && std::path::Path::new(p).is_file()) {
            fallback_apply(path, fit)?;
            return Ok(());
        }
        Err(if last_error.is_empty() {
            "No previous wallpaper files are still available".into()
        } else {
            last_error
        })
    }

    #[allow(dead_code)]
    pub fn execute(&self, kind: &WallpaperActionKind) {
        match kind {
            WallpaperActionKind::Apply { path, monitor_id, fit } => {
                let _ = self.apply(path, monitor_id, fit);
            }
            WallpaperActionKind::Restore { paths, fit } => {
                let _ = self.restore(paths, fit);
            }
            WallpaperActionKind::Notify { title, body } => self.notify(title, body),
        }
    }
}

/// Fallback for sessions without `IDesktopWallpaper`: sets the classic
/// per-user desktop wallpaper through `SystemParametersInfoW`, after writing
/// the matching fit style to `HKCU\Control Panel\Desktop`.
fn fallback_apply(path: &str, fit: &str) -> Result<(), String> {
    let (style, tile) = style_for_fit(fit);
    set_desktop_style(style, tile);
    let wpath = wide(path);
    // SAFETY: valid NUL terminated string; flags request a live refresh.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            Some(wpath.as_ptr() as *mut c_void),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
    };
    if ok.is_ok() {
        Ok(())
    } else {
        Err(format!(
            "SystemParametersInfoW(SPI_SETDESKWALLPAPER) failed: {}",
            unsafe { GetLastError().0 }
        ))
    }
}

fn set_desktop_style(style: &str, tile: &str) {
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegSetValueExW, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ,
    };
    let mut key = windows::Win32::System::Registry::HKEY::default();
    // SAFETY: standard registry writes under the current user's Desktop key.
    unsafe {
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("Control Panel\\Desktop"),
            Some(0),
            KEY_SET_VALUE,
            &mut key,
        )
        .is_err()
        {
            return;
        }
        let write = |name: PCWSTR, value: &str| {
            let wv = wide(value);
            let bytes = std::slice::from_raw_parts(wv.as_ptr() as *const u8, wv.len() * 2);
            let _ = RegSetValueExW(key, name, Some(0), REG_SZ, Some(bytes));
        };
        write(w!("WallpaperStyle"), style);
        write(w!("TileWallpaper"), tile);
        let _ = RegCloseKey(key);
    }
}

fn enumerate_with_gdi() -> Vec<MonitorInfo> {
    unsafe extern "system" fn cb(hmon: HMONITOR, _hdc: HDC, _rect: *mut RECT, lparam: LPARAM) -> windows::core::BOOL {
        let out = &mut *(lparam.0 as *mut Vec<MonitorInfo>);
        // SAFETY: MONITORINFOEXW initialized with cbSize as required.
        let mut mi = MONITORINFOEXW::default();
        mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(hmon, &mut mi as *mut _ as *mut _).as_bool() {
            let len = mi.szDevice.iter().position(|&c| c == 0).unwrap_or(mi.szDevice.len());
            let id = String::from_utf16_lossy(&mi.szDevice[..len]);
            let r = mi.monitorInfo.rcMonitor;
            out.push(MonitorInfo {
                name: format!("Display {} ({}x{})", out.len() + 1, r.right - r.left, r.bottom - r.top),
                id,
                width: r.right - r.left,
                height: r.bottom - r.top,
                primary: (mi.monitorInfo.dwFlags & 1) != 0,
            });
        }
        windows::core::BOOL(1)
    }
    let mut out: Vec<MonitorInfo> = Vec::new();
    // SAFETY: callback only appends to the vector for the duration of the call.
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut out as *mut _ as isize));
    }
    out
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    // Shell_NotifyIconW callback message registered in `create_tray`.
    if msg == 0x8001 {
        match lparam.0 as u32 {
            // A single left click (button released) opens the window; a
            // double click also counts as "open" (the GUI is single-instance).
            WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
                PENDING_ACTION.store(CMD_OPEN as i32, Ordering::SeqCst);
                return windows::Win32::Foundation::LRESULT(0);
            }
            WM_RBUTTONUP | WM_CONTEXTMENU => {
                show_tray_menu(hwnd);
                return windows::Win32::Foundation::LRESULT(0);
            }
            _ => {}
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

pub fn current_session_id() -> u32 {
    let mut sid = 0u32;
    // SAFETY: plain Win32 query.
    if unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut sid) }.is_ok() {
        sid
    } else {
        0
    }
}

/// Acquire the per-session single-instance mutex.
pub fn acquire_single_instance() -> bool {
    // SAFETY: named mutex is released when the process exits.
    unsafe {
        match CreateMutexW(None, false, w!("Local\\WallpaperAIUserAgent")) {
            Ok(handle) => {
                if GetLastError() == ERROR_ALREADY_EXISTS {
                    false
                } else {
                    std::mem::forget(handle);
                    true
                }
            }
            Err(_) => true,
        }
    }
}
