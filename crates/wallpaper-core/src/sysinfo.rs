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

/// `WTS_CONNECTSTATE_CLASS::WTSActive`: a user is logged on to the session.
pub const WTS_STATE_ACTIVE: u32 = 0;
/// `WTS_CONNECTSTATE_CLASS::WTSConnected`: the session is connected to the
/// terminal but nobody is signed in (for example the logon screen).
pub const WTS_STATE_CONNECTED: u32 = 1;
/// `WTS_CONNECTSTATE_CLASS::WTSDisconnected`: a user is still logged on but
/// the session is not attached to a console/RDP connection.
pub const WTS_STATE_DISCONNECTED: u32 = 4;

#[repr(C)]
struct WtsSessionInfoW {
    session_id: u32,
    station_name: *mut u16,
    state: u32,
}

#[link(name = "wtsapi32")]
extern "system" {
    fn WTSEnumerateSessionsW(
        server: *mut c_void,
        reserved: u32,
        version: u32,
        session_info: *mut *mut WtsSessionInfoW,
        count: *mut u32,
    ) -> i32;
}

/// One entry of the Windows Terminal Services session table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionEntry {
    pub id: u32,
    pub state: u32,
    /// Signed-in user name, empty when nobody is logged on to the session.
    pub user: String,
    /// Window station name (`console`, `rdp-tcp#0`, ...).
    pub station: String,
}

/// Enumerate the local session table (sorted by session id).
///
/// Unlike `WTSGetActiveConsoleSessionId`, this sees RDP sessions while the
/// physical console sits at the logon screen with no signed-in user.
pub fn enumerate_sessions() -> Vec<SessionEntry> {
    let mut out = Vec::new();
    unsafe {
        let mut info: *mut WtsSessionInfoW = std::ptr::null_mut();
        let mut count = 0u32;
        if WTSEnumerateSessionsW(WTS_CURRENT_SERVER_HANDLE, 0, 1, &mut info, &mut count) == 0
            || info.is_null()
        {
            return out;
        }
        for i in 0..count as usize {
            let s = &*info.add(i);
            let station = if s.station_name.is_null() {
                String::new()
            } else {
                let mut len = 0usize;
                while *s.station_name.add(len) != 0 {
                    len += 1;
                }
                String::from_utf16_lossy(std::slice::from_raw_parts(s.station_name, len))
            };
            out.push(SessionEntry {
                id: s.session_id,
                state: s.state,
                user: session_user(s.session_id).unwrap_or_default(),
                station,
            });
        }
        WTSFreeMemory(info as *mut c_void);
    }
    out.sort_by_key(|s| s.id);
    out
}

/// Pick the active sessions that have a real signed-in user and are usable by
/// a session-0 service.
///
/// Eligible sessions are `WTSActive`, have a non-empty user name, are not the
/// caller's own session and are not session 0. Order:
/// 1. `preferred` when it is eligible (the user the state machine considers
///    interactive, e.g. reported by the tray agent),
/// 2. the console session when it has a user (preserves the original
///    console-first preference),
/// 3. the remaining sessions, newest (highest id) first.
///
/// A console session sitting at the logon screen (`WTSConnected`, empty user)
/// is never returned, which is what broke GPU generation on RDP-only logons.
pub fn select_user_sessions(
    entries: &[SessionEntry],
    exclude_session: u32,
    preferred: Option<u32>,
    console_session: Option<u32>,
) -> Vec<u32> {
    let eligible: Vec<&SessionEntry> = entries
        .iter()
        .filter(|e| {
            e.state == WTS_STATE_ACTIVE
                && e.id != 0
                && e.id != exclude_session
                && !e.user.trim().is_empty()
        })
        .collect();
    let mut out = Vec::new();
    if let Some(p) = preferred {
        if eligible.iter().any(|e| e.id == p) {
            out.push(p);
        }
    }
    if let Some(c) = console_session {
        if eligible.iter().any(|e| e.id == c) && !out.contains(&c) {
            out.push(c);
        }
    }
    let mut rest: Vec<u32> = eligible
        .iter()
        .map(|e| e.id)
        .filter(|id| !out.contains(id))
        .collect();
    rest.sort_unstable_by(|a, b| b.cmp(a));
    out.extend(rest);
    out
}

/// Ordered active interactive user sessions (see [`select_user_sessions`]),
/// excluding the calling process's own session.
pub fn active_user_sessions(preferred: Option<u32>) -> Vec<u32> {
    let entries = enumerate_sessions();
    select_user_sessions(
        &entries,
        current_session_id(),
        preferred,
        active_console_session(),
    )
}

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

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: u32, state: u32, user: &str, station: &str) -> SessionEntry {
        SessionEntry {
            id,
            state,
            user: user.to_string(),
            station: station.to_string(),
        }
    }

    #[test]
    fn rdp_session_is_selected_when_console_has_no_signed_in_user() {
        // Reproduction of the RDP bug: console session 2 sits at the logon
        // screen (Connected, empty user), the user is signed in on RDP
        // session 1 (Active). The old code returned console session 2 and
        // WTSQueryUserToken(2) failed with ERROR_NO_TOKEN (1008).
        let entries = vec![
            entry(1, WTS_STATE_ACTIVE, "user", "rdp-tcp#0"),
            entry(2, WTS_STATE_CONNECTED, "", "console"),
        ];
        assert_eq!(select_user_sessions(&entries, 0, None, Some(2)), vec![1]);
        // The preferred (agent-reported) session is still the first choice.
        assert_eq!(select_user_sessions(&entries, 0, Some(1), Some(2)), vec![1]);
    }

    #[test]
    fn console_with_user_stays_first_then_rdp_then_newest() {
        let entries = vec![
            entry(1, WTS_STATE_ACTIVE, "local", "console"),
            entry(4, WTS_STATE_ACTIVE, "older", "rdp-tcp#1"),
            entry(3, WTS_STATE_ACTIVE, "newer", "rdp-tcp#0"),
        ];
        assert_eq!(
            select_user_sessions(&entries, 0, None, Some(1)),
            vec![1, 4, 3]
        );
        // A preferred session overrides the console-first default.
        assert_eq!(
            select_user_sessions(&entries, 0, Some(3), Some(1)),
            vec![3, 1, 4]
        );
        // A preferred session that is not active-with-user is ignored.
        assert_eq!(
            select_user_sessions(&entries, 0, Some(2), Some(1)),
            vec![1, 4, 3]
        );
    }

    #[test]
    fn ineligible_sessions_are_never_returned() {
        let entries = vec![
            entry(0, WTS_STATE_ACTIVE, "svc", "Services"),
            entry(1, WTS_STATE_CONNECTED, "", "console"),
            entry(2, WTS_STATE_ACTIVE, "", "rdp-tcp#0"),
            entry(3, WTS_STATE_DISCONNECTED, "away", "rdp-tcp#1"),
            entry(4, WTS_STATE_ACTIVE, "me", "rdp-tcp#2"),
            entry(5, 6, "listener", "rdp-tcp"),
            entry(6, WTS_STATE_ACTIVE, "   ", "rdp-tcp#3"),
        ];
        // Excluding the caller's own session (4) leaves nothing usable.
        assert!(select_user_sessions(&entries, 4, None, Some(1)).is_empty());
        // From session 0 only the active session with a real user is usable.
        assert_eq!(select_user_sessions(&entries, 0, None, Some(1)), vec![4]);
    }

    #[test]
    fn preferred_console_and_duplicates_are_ordered_without_repeats() {
        let entries = vec![
            entry(2, WTS_STATE_ACTIVE, "a", "console"),
            entry(5, WTS_STATE_ACTIVE, "b", "rdp-tcp#0"),
        ];
        // Console preferred: it must appear only once (not again as console).
        assert_eq!(
            select_user_sessions(&entries, 0, Some(2), Some(2)),
            vec![2, 5]
        );
        // No console id available: preferred then newest first.
        assert_eq!(select_user_sessions(&entries, 0, Some(5), None), vec![5, 2]);
    }
}
