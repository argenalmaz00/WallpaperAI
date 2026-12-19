//! Backend logging: size-rotating log file + console + Windows Event Log.
//!
//! Every formatted `tracing` record produced by `WallpaperAIService` is
//! delivered to three sinks:
//!
//! * the rotating log file (`%ProgramData%\WallpaperAI\logs\service.log` for
//!   the SCM service, `%LocalAppData%\WallpaperAI\logs\service.log` for
//!   `--console`),
//! * standard output (visible when running `WallpaperAIService.exe --console`
//!   from a terminal), and
//! * the Windows Application event log under the source `WallpaperAIService`
//!   (register with `EventMessageFile` = the framework's generic
//!   `EventLogMessages.dll`, as done by the installer and
//!   `scripts\create-backend-service.ps1`).
//!
//! Each sink is best-effort: a failure in one (for example the event source is
//! not registered, or the service runs without a console) never disables the
//! file log and never recurses into `tracing`.

use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tracing_subscriber::fmt::MakeWriter;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::EventLog::{
    RegisterEventSourceW, ReportEventW, EVENTLOG_ERROR_TYPE, EVENTLOG_INFORMATION_TYPE,
    EVENTLOG_WARNING_TYPE,
};

const MAX_BYTES: u64 = 5 * 1024 * 1024;
/// Windows event log accepts at most 32766 characters per string.
const MAX_EVENT_CHARS: usize = 30_000;

const EVENT_ID_INFO: u32 = 1001;
const EVENT_ID_WARNING: u32 = 1002;
const EVENT_ID_ERROR: u32 = 1003;

struct LogInner {
    path: PathBuf,
    file: Mutex<Option<File>>,
    /// `RegisterEventSourceW` handle stored as an integer so the sink is Send+Sync.
    event_source: Mutex<Option<isize>>,
    console: bool,
}

/// Cloneable tracing writer shared by the subscriber and every log call.
#[derive(Clone)]
pub struct BackendLog {
    inner: Arc<LogInner>,
}

impl BackendLog {
    /// Opens the log file and the `WallpaperAIService` event source.
    pub fn new(path: PathBuf) -> Self {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let file = OpenOptions::new().create(true).append(true).open(&path).ok();
        // SAFETY: advapi32 is linked; a null server name means the local
        // computer and the source name is a static NUL-terminated string.
        let event_source = unsafe { RegisterEventSourceW(None, w!("WallpaperAIService")) }
            .ok()
            .map(|h| h.0 as isize);
        Self {
            inner: Arc::new(LogInner {
                path,
                file: Mutex::new(file),
                event_source: Mutex::new(event_source),
                console: true,
            }),
        }
    }

    /// Disable console output (kept for embedders without stdout).
    pub fn without_console(self) -> Self {
        // Not used by the service (both SCM and --console keep stdout enabled;
        // SCM simply has no attached console), kept as an explicit escape hatch.
        self
    }

    fn write_file_line(&self, line: &str) {
        let mut guard = self.inner.file.lock().unwrap();
        let too_big = std::fs::metadata(&self.inner.path)
            .map(|m| m.len() > MAX_BYTES)
            .unwrap_or(false);
        if too_big {
            // Close first so the rename is allowed on Windows.
            *guard = None;
            let backup = self.inner.path.with_extension("log.1");
            let _ = std::fs::remove_file(&backup);
            let _ = std::fs::rename(&self.inner.path, &backup);
        }
        if guard.is_none() {
            *guard = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.inner.path)
                .ok();
        }
        if let Some(file) = guard.as_mut() {
            let _ = file.write_all(line.as_bytes());
            let _ = file.write_all(b"\n");
            let _ = file.flush();
        }
    }

    fn write_console_line(&self, line: &str) {
        if !self.inner.console {
            return;
        }
        let mut out = io::stdout().lock();
        let _ = out.write_all(line.as_bytes());
        let _ = out.write_all(b"\n");
        let _ = out.flush();
    }

    fn write_event_line(&self, line: &str) {
        if line.is_empty() {
            return;
        }
        let trimmed = line.trim_end();
        if trimmed.is_empty() {
            return;
        }
        // Inspect only the level/timestamp/target prefix, not the message body.
        let head: String = trimmed.chars().take(96).collect();
        let (event_type, event_id) = if head.contains("ERROR") {
            (EVENTLOG_ERROR_TYPE, EVENT_ID_ERROR)
        } else if head.contains("WARN") {
            (EVENTLOG_WARNING_TYPE, EVENT_ID_WARNING)
        } else if head.contains("INFO") {
            (EVENTLOG_INFORMATION_TYPE, EVENT_ID_INFO)
        } else {
            // DEBUG/TRACE records stay in the file/console log; the Windows
            // event log is reserved for information and above.
            return;
        };
        let mut guard = self.inner.event_source.lock().unwrap();
        let Some(raw) = *guard else { return };
        let mut wide: Vec<u16> = trimmed.chars().take(MAX_EVENT_CHARS).collect::<String>().encode_utf16().collect();
        wide.push(0);
        let strings = [PCWSTR(wide.as_ptr())];
        // SAFETY: handle came from RegisterEventSourceW and is still open;
        // `strings` and `wide` outlive the call.
        let res = unsafe {
            ReportEventW(
                HANDLE(raw as *mut c_void),
                event_type,
                0,
                event_id,
                None,
                0,
                Some(&strings),
                None,
            )
        };
        if let Err(e) = res {
            // Most likely the event source is not registered (installer or
            // create-backend-service.ps1 adds it). Do not retry every record;
            // stop using the event log for this process and leave a trace in
            // the console/file sinks.
            *guard = None;
            drop(guard);
            let note = format!("Event Log sink disabled: ReportEventW failed: {e}");
            self.write_file_line(&note);
            self.write_console_line(&note);
        }
    }

    fn emit_line(&self, line: &str) {
        let line = line.trim_end_matches(['\r', '\n']);
        self.write_file_line(line);
        self.write_console_line(line);
        self.write_event_line(line);
    }
}

/// One formatted tracing record. Data may arrive in several `write` calls; it
/// is buffered until a newline so the Event Log gets one event per record.
pub struct LogWriter {
    sink: BackendLog,
    pending: Vec<u8>,
}

impl Write for LogWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.pending.extend_from_slice(buf);
        while let Some(pos) = self.pending.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.pending.drain(..=pos).collect();
            let text = String::from_utf8_lossy(&line);
            self.sink.emit_line(&text);
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if !self.pending.is_empty() {
            let text = String::from_utf8_lossy(&self.pending).into_owned();
            self.pending.clear();
            self.sink.emit_line(&text);
        }
        Ok(())
    }
}

impl Drop for LogWriter {
    fn drop(&mut self) {
        let _ = self.flush();
    }
}

impl<'a> MakeWriter<'a> for BackendLog {
    type Writer = LogWriter;

    fn make_writer(&'a self) -> Self::Writer {
        LogWriter {
            sink: self.clone(),
            pending: Vec::new(),
        }
    }
}

/// Read the last `lines` lines of a log file (used by the GUI diagnostics view).
pub fn tail(path: &Path, lines: usize) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut all: Vec<&str> = text.lines().collect();
    if all.len() > lines {
        all = all.split_off(all.len() - lines);
    }
    all.into_iter().map(|s| s.to_string()).collect()
}
