//! Windows system resource sampling used by the idle-generation and quiet-mode logic.

use crate::types::SystemMetrics;
use std::ffi::c_void;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct FileTime {
    low: u32,
    high: u32,
}

impl FileTime {
    fn value(&self) -> u64 {
        ((self.high as u64) << 32) | self.low as u64
    }
}

#[repr(C)]
struct MemoryStatusEx {
    length: u32,
    memory_load: u32,
    total_phys: u64,
    avail_phys: u64,
    total_page_file: u64,
    avail_page_file: u64,
    total_virtual: u64,
    avail_virtual: u64,
    avail_extended_virtual: u64,
}

#[repr(C)]
struct LastInputInfo {
    cb_size: u32,
    dw_time: u32,
}

#[repr(C)]
#[derive(Default)]
struct SystemPowerStatus {
    ac_line_status: u8,
    battery_flag: u8,
    battery_life_percent: u8,
    system_status_flag: u8,
    battery_life_time: u32,
    battery_full_life_time: u32,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetSystemTimes(idle: *mut FileTime, kernel: *mut FileTime, user: *mut FileTime) -> i32;
    fn GlobalMemoryStatusEx(buffer: *mut MemoryStatusEx) -> i32;
    fn GetTickCount64() -> u64;
    fn GetSystemPowerStatus(status: *mut SystemPowerStatus) -> i32;
    fn GetSystemInfo(info: *mut SystemInfo);
    fn WTSGetActiveConsoleSessionId() -> u32;
    fn ProcessIdToSessionId(process_id: u32, session_id: *mut u32) -> i32;
    fn GetCurrentProcessId() -> u32;
}

#[link(name = "wtsapi32")]
extern "system" {
    fn WTSQuerySessionInformationW(
        server: *mut c_void,
        session_id: u32,
        info_class: i32,
        buffer: *mut *mut u16,
        bytes_returned: *mut u32,
    ) -> i32;
    fn WTSFreeMemory(memory: *mut c_void);
}

const WTS_CURRENT_SERVER_HANDLE: *mut c_void = std::ptr::null_mut();
const WTS_USER_NAME: i32 = 5;
const WTS_INFO_EX: i32 = 25;

#[repr(C)]
struct SystemInfo {
    processor_architecture: u16,
    reserved: u16,
    page_size: u32,
    min_app_address: *mut c_void,
    max_app_address: *mut c_void,
    active_processor_mask: usize,
    number_of_processors: u32,
    processor_type: u32,
    allocation_granularity: u32,
    processor_level: u16,
    processor_revision: u16,
}

#[link(name = "user32")]
extern "system" {
    fn GetLastInputInfo(info: *mut LastInputInfo) -> i32;
}

/// Stateful sampler; call [`SystemSampler::sample`] roughly once per second.
#[derive(Default)]
pub struct SystemSampler {
    prev_idle: u64,
    prev_kernel: u64,
    prev_user: u64,
    have_prev: bool,
    logical_cpus: u32,
}

impl SystemSampler {
    pub fn new() -> Self {
        let mut s = Self::default();
        s.logical_cpus = logical_cpu_count();
        s
    }

    pub fn logical_cpus(&self) -> u32 {
        self.logical_cpus
    }

    /// Sample current CPU usage (since previous call), memory and power state.
    pub fn sample(&mut self) -> SystemMetrics {
        let mut m = SystemMetrics {
            logical_cpus: self.logical_cpus,
            ..Default::default()
        };

        unsafe {
            // CPU usage from GetSystemTimes deltas.
            let (mut idle, mut kernel, mut user) = (FileTime::default(), FileTime::default(), FileTime::default());
            if GetSystemTimes(&mut idle, &mut kernel, &mut user) != 0 {
                let (i, k, u) = (idle.value(), kernel.value(), user.value());
                if self.have_prev {
                    let di = i.saturating_sub(self.prev_idle);
                    let dk = k.saturating_sub(self.prev_kernel);
                    let du = u.saturating_sub(self.prev_user);
                    let total = dk.saturating_add(du);
                    if total > 0 {
                        m.cpu_percent = (100.0 * (1.0 - (di as f64 / total as f64))).clamp(0.0, 100.0) as f32;
                    }
                }
                self.prev_idle = i;
                self.prev_kernel = k;
                self.prev_user = u;
                self.have_prev = true;
            }

            // Memory.
            let mut mem = MemoryStatusEx {
                length: std::mem::size_of::<MemoryStatusEx>() as u32,
                memory_load: 0,
                total_phys: 0,
                avail_phys: 0,
                total_page_file: 0,
                avail_page_file: 0,
                total_virtual: 0,
                avail_virtual: 0,
                avail_extended_virtual: 0,
            };
            if GlobalMemoryStatusEx(&mut mem) != 0 {
                m.total_ram_mb = mem.total_phys / (1024 * 1024);
                m.avail_ram_mb = mem.avail_phys / (1024 * 1024);
            }

            // Idle time since last user input (mouse/keyboard).
            m.idle_secs = idle_seconds();

            // Power / battery state.
            let mut ps = SystemPowerStatus::default();
            if GetSystemPowerStatus(&mut ps) != 0 {
                m.on_battery = ps.ac_line_status == 0;
                if ps.battery_life_percent <= 100 {
                    m.battery_percent = Some(ps.battery_life_percent);
                }
            }
        }
        m
    }
}

/// Simpler stateless snapshot for callers that do not need CPU deltas.
pub fn quick_memory_mb() -> (u64, u64) {
    let mut mem = MemoryStatusEx {
        length: std::mem::size_of::<MemoryStatusEx>() as u32,
        memory_load: 0,
        total_phys: 0,
        avail_phys: 0,
        total_page_file: 0,
        avail_page_file: 0,
        total_virtual: 0,
        avail_virtual: 0,
        avail_extended_virtual: 0,
    };
    unsafe {
        if GlobalMemoryStatusEx(&mut mem) != 0 {
            (mem.total_phys / (1024 * 1024), mem.avail_phys / (1024 * 1024))
        } else {
            (0, 0)
        }
    }
}

#[link(name = "user32")]
extern "system" {
    fn GetSystemMetrics(index: i32) -> i32;
}

/// Primary display dimensions in pixels of the calling process desktop.
/// Used as a fallback desktop target when no interactive agent monitor list
/// is available (e.g. console-mode service).
pub fn primary_screen_size() -> Option<(u32, u32)> {
    unsafe {
        let w = GetSystemMetrics(0); // SM_CXSCREEN
        let h = GetSystemMetrics(1); // SM_CYSCREEN
        if w >= 64 && h >= 64 {
            Some((w as u32, h as u32))
        } else {
            None
        }
    }
}

pub fn is_on_battery() -> bool {
    let mut ps = SystemPowerStatus::default();
    unsafe {
        if GetSystemPowerStatus(&mut ps) != 0 {
            return ps.ac_line_status == 0;
        }
    }
    false
}

/// Number of logical processors on this machine.
pub fn logical_cpu_count() -> u32 {
    unsafe {
        let mut info: SystemInfo = std::mem::zeroed();
        GetSystemInfo(&mut info);
        info.number_of_processors.max(1)
    }
}

/// Seconds since the last keyboard/mouse input in the calling session.
pub fn idle_seconds() -> u64 {
    unsafe {
        let mut lii = LastInputInfo {
            cb_size: std::mem::size_of::<LastInputInfo>() as u32,
            dw_time: 0,
        };
        if GetLastInputInfo(&mut lii) != 0 {
            let now32 = GetTickCount64() as u32;
            (now32.wrapping_sub(lii.dw_time) as u64) / 1000
        } else {
            0
        }
    }
}

/// Session id of the calling process (0 for services running in session 0).
pub fn current_session_id() -> u32 {
    let mut sid = 0u32;
    unsafe {
        if ProcessIdToSessionId(GetCurrentProcessId(), &mut sid) == 0 {
            0
        } else {
            sid
        }
    }
}

/// Session id of the active interactive console session, if any.
pub fn active_console_session() -> Option<u32> {
    let id = unsafe { WTSGetActiveConsoleSessionId() };
    if id == u32::MAX {
        None
    } else {
        Some(id)
    }
}

/// User name logged on to `session_id` (None when the session has no user).
pub fn session_user(session_id: u32) -> Option<String> {
    unsafe {
        let mut buf: *mut u16 = std::ptr::null_mut();
        let mut bytes = 0u32;
        if WTSQuerySessionInformationW(
            WTS_CURRENT_SERVER_HANDLE,
            session_id,
            WTS_USER_NAME,
            &mut buf,
            &mut bytes,
        ) == 0
            || buf.is_null()
        {
            return None;
        }
        let len = (bytes as usize / 2).max(1);
        let slice = std::slice::from_raw_parts(buf as *const u16, len);
        let name = String::from_utf16_lossy(slice)
            .trim_end_matches('\0')
            .trim()
            .to_string();
        WTSFreeMemory(buf as *mut c_void);
        if name.is_empty() {
            None
        } else {
            Some(name)
        }
    }
}

/// Lock state of a session desktop. `None` when the state is unavailable.
///
/// Uses `WTS_INFO_EX` (`WTSSessionInfoEx`, 25). The returned buffer is a
/// `WTSINFOEXW`: `Level` (u32) at offset 0, 4 bytes padding (the data union is
/// 8-byte aligned because of the LARGE_INTEGER timestamps), then
/// `WTSINFOEX_LEVEL1_W`: `SessionId` at 8, `SessionState` at 12, `SessionFlags`
/// at 16 (verified on Windows 11: bytes 16..20 are 1 when unlocked).
/// `SessionFlags` is 0 (`WTS_SESSIONSTATE_LOCK`) or 1
/// (`WTS_SESSIONSTATE_UNLOCK`); 0xFFFFFFFF means unknown.
pub fn session_locked(session_id: u32) -> Option<bool> {
    unsafe {
        let mut buf: *mut u16 = std::ptr::null_mut();
        let mut bytes = 0u32;
        if WTSQuerySessionInformationW(
            WTS_CURRENT_SERVER_HANDLE,
            session_id,
            WTS_INFO_EX,
            &mut buf,
            &mut bytes,
        ) == 0
            || buf.is_null()
        {
            return None;
        }
        let out = if bytes >= 20 {
            let p = buf as *const u8;
            let level = std::ptr::read_unaligned(p as *const u32);
            let flags = std::ptr::read_unaligned(p.add(16) as *const i32);
            if level == 1 {
                match flags {
                    0 => Some(true),
                    1 => Some(false),
                    _ => None,
                }
            } else {
                None
            }
        } else {
            None
        };
        WTSFreeMemory(buf as *mut c_void);
        out
    }
}
