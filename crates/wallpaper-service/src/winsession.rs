//! Launching helper processes in the active interactive user session.
//!
//! `WallpaperAIService` runs as LocalSystem in session 0. On this Windows 11
//! Hyper-V GPU-PV guest the NVIDIA Vulkan driver only enumerates the GPU inside
//! the interactive user session (session 1): a worker started in session 0
//! silently falls back to the CPU backend while the service still believes the
//! job ran on Vulkan. To keep GPU generation real, the service starts the
//! inference worker (and short-lived device probes) in the active console
//! session using the logged-in user's token (`WTSQueryUserToken` +
//! `DuplicateTokenEx` + `CreateProcessAsUserW`).
//!
//! When the service is run in a user session (`--console` from a terminal),
//! the caller keeps using a normal child process.

use std::ffi::{c_void, OsStr, OsString};
use std::fs::File;
use std::io::Read;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, IntoRawHandle, OwnedHandle, RawHandle};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use wallpaper_core::DeviceInfo;

type Handle = *mut c_void;
type Bool = i32;

const INVALID_HANDLE_VALUE: Handle = -1isize as Handle;
const HANDLE_FLAG_INHERIT: u32 = 0x1;
const STARTF_USESHOWWINDOW: u32 = 0x1;
const STARTF_USESTDHANDLES: u32 = 0x100;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CREATE_UNICODE_ENVIRONMENT: u32 = 0x0000_0400;
const SW_HIDE: u16 = 0;
const TOKEN_ADJUST_PRIVILEGES: u32 = 0x20;
const TOKEN_QUERY: u32 = 0x8;
const SE_PRIVILEGE_ENABLED: u32 = 0x2;
const SECURITY_IMPERSONATION: u32 = 2;
const TOKEN_PRIMARY: u32 = 1;
const WAIT_OBJECT_0: u32 = 0x0;
const FILE_SHARE_READ: u32 = 0x1;
const FILE_SHARE_WRITE: u32 = 0x2;
const OPEN_EXISTING: u32 = 3;
const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;

#[repr(C)]
struct SecurityAttributes {
    n_length: u32,
    lp_security_descriptor: *mut c_void,
    b_inherit_handle: i32,
}

#[repr(C)]
struct StartupInfoW {
    cb: u32,
    lp_reserved: *mut u16,
    lp_desktop: *mut u16,
    lp_title: *mut u16,
    dw_x: u32,
    dw_y: u32,
    dw_x_size: u32,
    dw_y_size: u32,
    dw_x_count_chars: u32,
    dw_y_count_chars: u32,
    dw_fill_attribute: u32,
    dw_flags: u32,
    w_show_window: u16,
    cb_reserved2: u16,
    lp_reserved2: *mut u8,
    h_std_input: Handle,
    h_std_output: Handle,
    h_std_error: Handle,
}

#[repr(C)]
struct ProcessInformation {
    h_process: Handle,
    h_thread: Handle,
    dw_process_id: u32,
    dw_thread_id: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Luid {
    low_part: u32,
    high_part: i32,
}

#[repr(C)]
struct LuidAndAttributes {
    luid: Luid,
    attributes: u32,
}

#[repr(C)]
struct TokenPrivileges {
    privilege_count: u32,
    privileges: [LuidAndAttributes; 1],
}

#[link(name = "kernel32")]
extern "system" {
    fn CreatePipe(read: *mut Handle, write: *mut Handle, attrs: *mut SecurityAttributes, size: u32) -> Bool;
    fn SetHandleInformation(handle: Handle, mask: u32, flags: u32) -> Bool;
    fn CloseHandle(handle: Handle) -> Bool;
    fn CreateFileW(
        name: *const u16,
        access: u32,
        share: u32,
        sa: *mut SecurityAttributes,
        disposition: u32,
        flags: u32,
        template: Handle,
    ) -> Handle;
    fn WaitForSingleObject(handle: Handle, ms: u32) -> u32;
    fn TerminateProcess(handle: Handle, code: u32) -> Bool;
    fn GetExitCodeProcess(handle: Handle, code: *mut u32) -> Bool;
    fn GetCurrentProcess() -> Handle;
    fn GetCurrentProcessId() -> u32;
    fn ProcessIdToSessionId(pid: u32, sid: *mut u32) -> Bool;
}

#[link(name = "advapi32")]
extern "system" {
    fn OpenProcessToken(process: Handle, access: u32, token: *mut Handle) -> Bool;
    fn DuplicateTokenEx(
        existing: Handle,
        access: u32,
        attrs: *mut SecurityAttributes,
        imp_level: u32,
        token_type: u32,
        new_token: *mut Handle,
    ) -> Bool;
    fn CreateProcessAsUserW(
        token: Handle,
        app: *const u16,
        cmdline: *mut u16,
        process_attrs: *const SecurityAttributes,
        thread_attrs: *const SecurityAttributes,
        inherit: Bool,
        flags: u32,
        env: *mut c_void,
        cwd: *const u16,
        si: *const StartupInfoW,
        pi: *mut ProcessInformation,
    ) -> Bool;
    fn LookupPrivilegeValueW(system: *const u16, name: *const u16, luid: *mut Luid) -> Bool;
    fn AdjustTokenPrivileges(
        token: Handle,
        disable_all: Bool,
        new_state: *const TokenPrivileges,
        buf_len: u32,
        prev: *mut c_void,
        ret_len: *mut u32,
    ) -> Bool;
}

#[link(name = "userenv")]
extern "system" {
    fn CreateEnvironmentBlock(env: *mut *mut c_void, token: Handle, inherit: Bool) -> Bool;
    fn DestroyEnvironmentBlock(env: *mut c_void) -> Bool;
}

#[link(name = "wtsapi32")]
extern "system" {
    fn WTSQueryUserToken(session_id: u32, token: *mut Handle) -> Bool;
}

/// Session id of the calling process (0 for a Windows service).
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

/// Preferred active interactive user session when it differs from the
/// caller's own session. `None` when running inside a user session or when no
/// signed-in user is attached to an active session.
///
/// Unlike the old implementation this does not trust
/// `WTSGetActiveConsoleSessionId()`: when the user connects over RDP the
/// physical console session may be sitting at the logon screen with nobody
/// signed in, so `WTSQueryUserToken(console)` fails with ERROR_NO_TOKEN.
#[allow(dead_code)]
pub fn user_session_for_service() -> Option<u32> {
    user_sessions_for_service(None).into_iter().next()
}

/// Ordered active interactive user sessions with a signed-in user that the
/// session-0 service may launch processes in. Empty outside session 0 (a
/// console-mode service uses normal child processes) and when no user is
/// signed in to an active session.
pub fn user_sessions_for_service(preferred: Option<u32>) -> Vec<u32> {
    if current_session_id() != 0 {
        return Vec::new();
    }
    wallpaper_core::sysinfo::active_user_sessions(preferred)
}

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

/// Append one Windows command-line argument with quoting/escaping.
fn append_quoted(out: &mut Vec<u16>, s: &OsStr) {
    out.push(b'"' as u16);
    let mut backslashes = 0usize;
    for ch in s.encode_wide() {
        if ch == b'\\' as u16 {
            backslashes += 1;
        } else if ch == b'"' as u16 {
            for _ in 0..=backslashes {
                out.push(b'\\' as u16);
            }
            backslashes = 0;
            out.push(b'"' as u16);
        } else {
            for _ in 0..backslashes {
                out.push(b'\\' as u16);
            }
            backslashes = 0;
            out.push(ch);
        }
    }
    for _ in 0..backslashes {
        out.push(b'\\' as u16);
    }
    out.push(b'"' as u16);
}

/// Handles returned by [`spawn_in_active_user_session`].
pub struct SessionProc {
    pub child: SessionChild,
    pub stdin: Option<File>,
    pub stdout: Option<File>,
}

/// A process started in another session; owned handle, killed on drop.
pub struct SessionChild {
    handle: OwnedHandle,
    pub pid: u32,
    pub session: u32,
}

impl SessionChild {
    /// Wait up to `timeout`; returns true when the process has exited.
    pub fn wait_timeout(&self, timeout: Duration) -> bool {
        let ms = timeout.as_millis().min(u32::MAX as u128) as u32;
        unsafe { WaitForSingleObject(self.handle.as_raw_handle() as Handle, ms) == WAIT_OBJECT_0 }
    }

    pub fn has_exited(&self) -> bool {
        self.wait_timeout(Duration::from_millis(0))
    }

    pub fn kill(&self) {
        unsafe {
            let _ = TerminateProcess(self.handle.as_raw_handle() as Handle, 1);
            let _ = WaitForSingleObject(self.handle.as_raw_handle() as Handle, 3000);
        }
    }

    pub fn exit_code(&self) -> Option<u32> {
        let mut code = 0u32;
        unsafe {
            if GetExitCodeProcess(self.handle.as_raw_handle() as Handle, &mut code) != 0 {
                Some(code)
            } else {
                None
            }
        }
    }
}

impl Drop for SessionChild {
    fn drop(&mut self) {
        if !self.has_exited() {
            unsafe {
                let _ = TerminateProcess(self.handle.as_raw_handle() as Handle, 1);
            }
        }
    }
}

fn enable_privilege(token: Handle, name: &str) {
    let wide_name: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let mut luid = Luid { low_part: 0, high_part: 0 };
    unsafe {
        if LookupPrivilegeValueW(std::ptr::null(), wide_name.as_ptr(), &mut luid) == 0 {
            return;
        }
        let tp = TokenPrivileges {
            privilege_count: 1,
            privileges: [LuidAndAttributes {
                luid,
                attributes: SE_PRIVILEGE_ENABLED,
            }],
        };
        let _ = AdjustTokenPrivileges(
            token,
            0,
            &tp,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
    }
}

fn enable_spawn_privileges() {
    unsafe {
        let mut token: Handle = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token) != 0
            && !token.is_null()
        {
            enable_privilege(token, "SeAssignPrimaryTokenPrivilege");
            enable_privilege(token, "SeIncreaseQuotaPrivilege");
            CloseHandle(token);
        }
    }
}

fn wrap(handle: Handle) -> OwnedHandle {
    unsafe { OwnedHandle::from_raw_handle(handle as RawHandle) }
}

fn create_inheritable_pipe() -> Result<(OwnedHandle, OwnedHandle), String> {
    let mut sa = SecurityAttributes {
        n_length: std::mem::size_of::<SecurityAttributes>() as u32,
        lp_security_descriptor: std::ptr::null_mut(),
        b_inherit_handle: 1,
    };
    let mut read: Handle = std::ptr::null_mut();
    let mut write: Handle = std::ptr::null_mut();
    if unsafe { CreatePipe(&mut read, &mut write, &mut sa, 0) } == 0 {
        return Err(format!("CreatePipe: {}", std::io::Error::last_os_error()));
    }
    Ok((wrap(read), wrap(write)))
}

/// Create a process in one specific `session` using that session's user token.
/// Errors are `(message, transient)`: `transient` is true for the
/// ERROR_NO_TOKEN race where the session exists but its user token is not
/// ready yet.
fn spawn_in_session_once(session: u32, exe: &Path, args: &[OsString]) -> Result<SessionProc, (String, bool)> {
    let mut sa = SecurityAttributes {
        n_length: std::mem::size_of::<SecurityAttributes>() as u32,
        lp_security_descriptor: std::ptr::null_mut(),
        b_inherit_handle: 1,
    };

    let mut user_token: Handle = std::ptr::null_mut();
    if unsafe { WTSQueryUserToken(session, &mut user_token) } == 0 || user_token.is_null() {
        let err = std::io::Error::last_os_error();
        let transient = err.raw_os_error() == Some(1008); // ERROR_NO_TOKEN
        let msg = if transient {
            format!("session {session}: WTSQueryUserToken: no user token yet ({err})")
        } else {
            format!("session {session}: WTSQueryUserToken failed: {err}")
        };
        return Err((msg, transient));
    }
    let user_token = wrap(user_token);

    let mut primary_raw: Handle = std::ptr::null_mut();
    let dup_ok = unsafe {
        DuplicateTokenEx(
            user_token.as_raw_handle() as Handle,
            0,
            std::ptr::null_mut(),
            SECURITY_IMPERSONATION,
            TOKEN_PRIMARY,
            &mut primary_raw,
        )
    };
    if dup_ok == 0 || primary_raw.is_null() {
        return Err((
            format!(
                "session {session}: DuplicateTokenEx: {}",
                std::io::Error::last_os_error()
            ),
            false,
        ));
    }
    let primary = wrap(primary_raw);
    drop(user_token);

    enable_spawn_privileges();

    let mut env: *mut c_void = std::ptr::null_mut();
    let env_ok = unsafe { CreateEnvironmentBlock(&mut env, primary.as_raw_handle() as Handle, 0) } != 0;
    if !env_ok {
        env = std::ptr::null_mut();
    }
    struct EnvGuard(*mut c_void);
    impl Drop for EnvGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    DestroyEnvironmentBlock(self.0);
                }
            }
        }
    }
    let _env_guard = EnvGuard(env);

    let (stdin_read, stdin_write) = create_inheritable_pipe().map_err(|e| (format!("session {session}: {e}"), false))?;
    if unsafe { SetHandleInformation(stdin_write.as_raw_handle() as Handle, HANDLE_FLAG_INHERIT, 0) } == 0 {
        return Err((
            format!(
                "session {session}: SetHandleInformation(stdin): {}",
                std::io::Error::last_os_error()
            ),
            false,
        ));
    }
    let (stdout_read, stdout_write) = create_inheritable_pipe().map_err(|e| (format!("session {session}: {e}"), false))?;
    if unsafe { SetHandleInformation(stdout_read.as_raw_handle() as Handle, HANDLE_FLAG_INHERIT, 0) } == 0 {
        return Err((
            format!(
                "session {session}: SetHandleInformation(stdout): {}",
                std::io::Error::last_os_error()
            ),
            false,
        ));
    }
    let nul_name: Vec<u16> = "NUL".encode_utf16().chain(std::iter::once(0)).collect();
    let nul_raw = unsafe {
        CreateFileW(
            nul_name.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            &mut sa,
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    };
    if nul_raw == INVALID_HANDLE_VALUE || nul_raw.is_null() {
        return Err((
            format!("session {session}: CreateFileW(NUL): {}", std::io::Error::last_os_error()),
            false,
        ));
    }
    let nul = wrap(nul_raw);

    let app = wide(exe.as_os_str());
    let mut cmdline: Vec<u16> = Vec::new();
    append_quoted(&mut cmdline, exe.as_os_str());
    for a in args {
        cmdline.push(b' ' as u16);
        append_quoted(&mut cmdline, a);
    }
    cmdline.push(0);
    let cwd = wide(exe.parent().unwrap_or_else(|| Path::new(".")).as_os_str());
    let desktop = wide(OsStr::new("winsta0\\default"));

    let mut si: StartupInfoW = unsafe { std::mem::zeroed() };
    si.cb = std::mem::size_of::<StartupInfoW>() as u32;
    si.lp_desktop = desktop.as_ptr() as *mut u16;
    si.dw_flags = STARTF_USESHOWWINDOW | STARTF_USESTDHANDLES;
    si.w_show_window = SW_HIDE;
    si.h_std_input = stdin_read.as_raw_handle() as Handle;
    si.h_std_output = stdout_write.as_raw_handle() as Handle;
    si.h_std_error = nul.as_raw_handle() as Handle;
    let mut pi: ProcessInformation = unsafe { std::mem::zeroed() };

    let ok = unsafe {
        CreateProcessAsUserW(
            primary.as_raw_handle() as Handle,
            app.as_ptr(),
            cmdline.as_mut_ptr(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            1,
            CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT,
            env,
            cwd.as_ptr(),
            &si,
            &mut pi,
        )
    };
    if ok == 0 || pi.h_process.is_null() {
        return Err((
            format!(
                "session {session}: CreateProcessAsUserW({}): {}",
                exe.display(),
                std::io::Error::last_os_error()
            ),
            false,
        ));
    }
    drop(nul);
    drop(stdout_write);
    drop(stdin_read);
    if !pi.h_thread.is_null() {
        drop(wrap(pi.h_thread));
    }
    drop(primary);

    let process = wrap(pi.h_process);
    let pid = pi.dw_process_id;
    let stdin = unsafe { File::from_raw_handle(stdin_write.into_raw_handle()) };
    let stdout = unsafe { File::from_raw_handle(stdout_read.into_raw_handle()) };
    Ok(SessionProc {
        child: SessionChild {
            handle: process,
            pid,
            session,
        },
        stdin: Some(stdin),
        stdout: Some(stdout),
    })
}

/// Start `exe` with `args` in an active interactive user session that has a
/// signed-in user.
///
/// Candidate sessions are ordered with `preferred` first, then the console
/// session when it has a user, then the newest remaining active session (see
/// [`wallpaper_core::sysinfo::select_user_sessions`]). For each candidate
/// `WTSQueryUserToken` is retried up to three times, 150 ms apart and
/// re-enumerating sessions in between, because a session that is signing in
/// or reconnecting can transiently fail with ERROR_NO_TOKEN (1008). The error
/// lists every failed attempt.
///
/// Stdin/stdout are connected to anonymous pipes; stderr goes to NUL.
pub fn spawn_in_user_session(
    exe: &Path,
    args: &[OsString],
    preferred: Option<u32>,
) -> Result<SessionProc, String> {
    let mut candidates = user_sessions_for_service(preferred);
    if candidates.is_empty() {
        let observed: Vec<String> = wallpaper_core::sysinfo::enumerate_sessions()
            .into_iter()
            .map(|s| {
                format!(
                    "session {} [{}] user={} state={}",
                    s.id,
                    if s.station.is_empty() { "?" } else { &s.station },
                    if s.user.is_empty() { "none" } else { &s.user },
                    s.state
                )
            })
            .collect();
        return Err(format!(
            "no active interactive session with a signed-in user is available ({} observed)",
            if observed.is_empty() {
                "no sessions".to_string()
            } else {
                observed.join("; ")
            }
        ));
    }
    let mut attempts: Vec<String> = Vec::new();
    for round in 0..3 {
        let mut transient = false;
        for &session in &candidates {
            match spawn_in_session_once(session, exe, args) {
                Ok(proc) => return Ok(proc),
                Err((msg, is_transient)) => {
                    transient |= is_transient;
                    if attempts.last().map(String::as_str) != Some(msg.as_str()) {
                        tracing::warn!("Interactive-session launch attempt failed: {msg}");
                        attempts.push(msg);
                    }
                }
            }
        }
        if !transient || round == 2 {
            break;
        }
        std::thread::sleep(Duration::from_millis(150));
        candidates = user_sessions_for_service(preferred);
        if candidates.is_empty() {
            attempts.push("retry: no active interactive session with a signed-in user".to_string());
            break;
        }
    }
    Err(format!(
        "could not start {} in an interactive user session: {}",
        exe.display(),
        attempts.join("; ")
    ))
}

/// Start `exe` in the first eligible interactive user session.
#[allow(dead_code)]
pub fn spawn_in_active_user_session(exe: &Path, args: &[OsString]) -> Result<SessionProc, String> {
    spawn_in_user_session(exe, args, None)
}

/// Locate `WallpaperAIInferenceWorker.exe` for an installation or dev tree.
pub fn find_worker_exe(app_home: &Path) -> PathBuf {
    for p in [
        app_home.join("WallpaperAIInferenceWorker.exe"),
        wallpaper_core::paths::exe_dir().join("WallpaperAIInferenceWorker.exe"),
    ] {
        if p.is_file() {
            return p;
        }
    }
    app_home.join("WallpaperAIInferenceWorker.exe")
}

/// Ask a short-lived worker process in the active user session to enumerate
/// the devices of `engine_dir`.
pub fn probe_engine_in_user_session(
    app_home: &Path,
    engine_dir: &Path,
    backend: &str,
    preferred: Option<u32>,
) -> Result<Vec<DeviceInfo>, String> {
    let worker = find_worker_exe(app_home);
    if !worker.is_file() {
        return Err(format!("worker executable not found: {}", worker.display()));
    }
    let args = vec![
        OsString::from("--probe-devices"),
        engine_dir.as_os_str().to_os_string(),
    ];
    let mut proc = spawn_in_user_session(&worker, &args, preferred)?;
    drop(proc.stdin.take());
    let mut stdout = proc.stdout.take().ok_or_else(|| "worker probe stdout unavailable".to_string())?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let res = stdout.read_to_end(&mut buf);
        (res, buf)
    });
    if !proc.child.wait_timeout(Duration::from_secs(30)) {
        proc.child.kill();
        let _ = reader.join();
        return Err(format!("device probe for {backend} timed out in session {}", proc.child.session));
    }
    let (read_res, buf) = reader.join().map_err(|_| "device probe reader thread panicked".to_string())?;
    read_res.map_err(|e| format!("read device probe output: {e}"))?;
    let text = String::from_utf8_lossy(&buf);
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(format!(
            "device probe for {backend} produced no output (exit code {:?})",
            proc.child.exit_code()
        ));
    }
    serde_json::from_str::<Vec<DeviceInfo>>(trimmed).map_err(|e| {
        format!(
            "parse device probe output for {backend}: {e}: {}",
            trimmed.chars().take(200).collect::<String>()
        )
    })
}

/// Probe cache entry helper type used by the service state.
pub type ProbeCache = std::sync::Mutex<std::collections::HashMap<String, (Instant, Vec<DeviceInfo>)>>;

/// Convenience for callers that already hold an `Arc` cache.
pub fn cached_probe(
    cache: &ProbeCache,
    app_home: &Path,
    engine_dir: &Path,
    backend: &str,
    ttl: Duration,
    preferred: Option<u32>,
) -> Result<Vec<DeviceInfo>, String> {
    let key = engine_dir.to_string_lossy().to_string();
    if let Some((t, v)) = cache.lock().unwrap().get(&key) {
        if t.elapsed() < ttl {
            return Ok(v.clone());
        }
    }
    let res = probe_engine_in_user_session(app_home, engine_dir, backend, preferred);
    if let Ok(v) = &res {
        cache.lock().unwrap().insert(key, (Instant::now(), v.clone()));
    }
    res
}
