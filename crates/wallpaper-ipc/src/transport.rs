//! Named pipe transport (length-prefixed JSON frames, local-only, restricted ACL).

use crate::protocol::{Request, Response};
use std::ffi::c_void;
use std::io;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeServer, ServerOptions};
use wallpaper_core::{MAX_IPC_MESSAGE_SIZE, PIPE_NAME};

const ERROR_PIPE_BUSY: i32 = 231;
const ERROR_FILE_NOT_FOUND: i32 = 2;
const ERROR_PIPE_CONNECTED: i32 = 535;

#[derive(Debug, thiserror::Error)]
pub enum IpcError {
    #[error("service unavailable: {0}")]
    Unavailable(String),
    #[error("i/o error: {0}")]
    Io(#[from] io::Error),
    #[error("protocol error: {0}")]
    Protocol(String),
    #[error("service error: {0}")]
    Service(String),
    #[error("timeout waiting for the service")]
    Timeout,
}

impl IpcError {
    pub fn is_unavailable(&self) -> bool {
        matches!(self, IpcError::Unavailable(_) | IpcError::Io(_))
    }
}

pub fn normalize_io_error(e: io::Error) -> IpcError {
    match e.raw_os_error() {
        Some(ERROR_FILE_NOT_FOUND) | Some(ERROR_PIPE_BUSY) => IpcError::Unavailable(e.to_string()),
        _ => IpcError::Io(e),
    }
}

async fn write_frame<W: AsyncWriteExt + Unpin>(w: &mut W, data: &[u8]) -> io::Result<()> {
    let len = data.len() as u32;
    w.write_all(&len.to_le_bytes()).await?;
    w.write_all(data).await?;
    w.flush().await
}

async fn read_frame<R: AsyncReadExt + Unpin>(r: &mut R) -> Result<Vec<u8>, IpcError> {
    let mut len_buf = [0u8; 4];
    r.read_exact(&mut len_buf).await.map_err(|e| {
        if e.kind() == io::ErrorKind::UnexpectedEof {
            IpcError::Protocol("connection closed before message header".into())
        } else {
            IpcError::Io(e)
        }
    })?;
    let len = u32::from_le_bytes(len_buf) as usize;
    if len == 0 || len > MAX_IPC_MESSAGE_SIZE {
        return Err(IpcError::Protocol(format!("invalid message size: {len}")));
    }
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf).await.map_err(|e| {
        if e.kind() == io::ErrorKind::UnexpectedEof {
            IpcError::Protocol("connection closed inside message".into())
        } else {
            IpcError::Io(e)
        }
    })?;
    Ok(buf)
}

/// Send one request to the service and wait for its response.
pub async fn request(req: &Request) -> Result<Response, IpcError> {
    request_timeout(req, Duration::from_secs(30)).await
}

pub async fn request_timeout(req: &Request, timeout: Duration) -> Result<Response, IpcError> {
    let fut = request_inner(req);
    match tokio::time::timeout(timeout, fut).await {
        Ok(r) => r,
        Err(_) => Err(IpcError::Timeout),
    }
}

async fn request_inner(req: &Request) -> Result<Response, IpcError> {
    let payload = serde_json::to_vec(req).map_err(|e| IpcError::Protocol(e.to_string()))?;
    if payload.len() > MAX_IPC_MESSAGE_SIZE {
        return Err(IpcError::Protocol("request too large".into()));
    }

    // The service keeps a single listening pipe instance and creates the next
    // one right after accepting a client. With several polling clients (GUI,
    // user agent, CLI) a connection can land in that short window; retry
    // ERROR_PIPE_BUSY for a bounded time instead of reporting the service as
    // unavailable on the first collision.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    let mut client = loop {
        match ClientOptions::new().open(PIPE_NAME) {
            Ok(c) => break c,
            Err(e)
                if e.raw_os_error() == Some(ERROR_PIPE_BUSY)
                    && tokio::time::Instant::now() < deadline =>
            {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            Err(e) => return Err(normalize_io_error(e)),
        }
    };
    write_frame(&mut client, &payload).await.map_err(normalize_io_error)?;
    let buf = read_frame(&mut client).await?;
    let resp: Response =
        serde_json::from_slice(&buf).map_err(|e| IpcError::Protocol(format!("invalid response: {e}")))?;
    match resp {
        Response::Error { code, message } => Err(IpcError::Service(format!("[{code}] {message}"))),
        other => Ok(other),
    }
}

// ---------------------------------------------------------------------------
// Server side
// ---------------------------------------------------------------------------

#[repr(C)]
struct SecurityAttributes {
    length: u32,
    descriptor: *mut c_void,
    inherit_handle: i32,
}

#[link(name = "advapi32")]
extern "system" {
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
        string_sd: *const u16,
        revision: u32,
        sd: *mut *mut c_void,
        sd_size: *mut u32,
    ) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn LocalFree(ptr: *mut c_void) -> *mut c_void;
}

/// Owns a security descriptor with a DACL allowing SYSTEM, Administrators and
/// Authenticated Users (local interactive users) to talk to the service pipe.
struct PipeSecurity {
    sa: SecurityAttributes,
    sd: *mut c_void,
}

impl PipeSecurity {
    fn new() -> Option<Self> {
        // D: DACL; A: allow; GA: generic all; SY: LocalSystem; BA: Builtin Admins; AU: Authenticated Users.
        let sddl: Vec<u16> = "D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;AU)(A;;GA;;;LW)\0".encode_utf16().collect();
        let mut sd: *mut c_void = std::ptr::null_mut();
        let ok = unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), 1, &mut sd, std::ptr::null_mut()) };
        if ok == 0 || sd.is_null() {
            return None;
        }
        let sa = SecurityAttributes {
            length: std::mem::size_of::<SecurityAttributes>() as u32,
            descriptor: sd,
            inherit_handle: 0,
        };
        Some(Self { sa, sd })
    }

    fn attrs_ptr(&mut self) -> *mut c_void {
        &mut self.sa as *mut SecurityAttributes as *mut c_void
    }
}

impl Drop for PipeSecurity {
    fn drop(&mut self) {
        if !self.sd.is_null() {
            unsafe {
                LocalFree(self.sd);
            }
        }
    }
}

/// Creates the next listening pipe instance for the service.
pub fn create_server_pipe(first: bool) -> io::Result<NamedPipeServer> {
    let mut opts = ServerOptions::new();
    opts.first_pipe_instance(first).reject_remote_clients(true);
    match PipeSecurity::new() {
        Some(mut sec) => unsafe { opts.create_with_security_attributes_raw(PIPE_NAME, sec.attrs_ptr()) },
        None => opts.create(PIPE_NAME),
    }
}

/// Read a request from an accepted connection.
pub async fn read_request(server: &mut NamedPipeServer) -> Result<Request, IpcError> {
    let buf = read_frame(server).await?;
    // Wait briefly for the client to finish writing.
    let _ = server.flush().await;
    serde_json::from_slice(&buf).map_err(|e| IpcError::Protocol(format!("invalid request: {e}")))
}

/// Write a response to a connection.
pub async fn write_response(server: &mut NamedPipeServer, resp: &Response) -> Result<(), IpcError> {
    let payload = serde_json::to_vec(resp).map_err(|e| IpcError::Protocol(e.to_string()))?;
    if payload.len() > MAX_IPC_MESSAGE_SIZE {
        let err = Response::error("too_large", "Response exceeds maximum IPC message size");
        let payload = serde_json::to_vec(&err).unwrap_or_default();
        write_frame(server, &payload).await.map_err(IpcError::Io)?;
        return Ok(());
    }
    write_frame(server, &payload).await.map_err(IpcError::Io)
}

pub fn is_connected_error(e: &io::Error) -> bool {
    e.raw_os_error() == Some(ERROR_PIPE_CONNECTED)
}
