//! GitHub Releases based application updates for Settings -> About.
//!
//! Everything here is user-initiated: checking releases, downloading the
//! installer asset and launching the installer only happen on explicit Tauri
//! command calls from the UI. No background polling and no automatic install.
//!
//! Network access uses WinHTTP from the Windows SDK (no extra crates) with the
//! system TLS stack, proxy detection, timeouts and a manual redirect loop that
//! validates every hop against an allowlist of GitHub hosts. Downloads are
//! written to `<app data>/updates`, verified against the release asset size
//! and SHA-256 digest (GitHub `digest` field, when present) plus a PE header
//! check, and only then become installable.
//!
//! The install guard (no active/queued generation, no enabled schedule due
//! within 10 minutes) lives in the background service and is queried over IPC
//! (`UPDATE_INSTALL_GUARD`); see `wallpaper-service/src/update_guard.rs`.

use std::cmp::Ordering as CmpOrdering;
use std::ffi::c_void;
use std::fs::{self, File};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager, State};
use wallpaper_core::{user_data_dir, VERSION};
use wallpaper_ipc::{Request, Response};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::System::Registry::{
    RegGetValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_ROUTINE_FLAGS,
    RRF_RT_REG_SZ, RRF_SUBKEY_WOW6432KEY, RRF_SUBKEY_WOW6464KEY,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Stable releases list (newest first). Using the list endpoint lets "no
/// releases published yet" (`[]`) be distinguished from a missing/private
/// repository (404).
const RELEASES_URL: &str =
    "https://api.github.com/repos/argenalmaz00/WallpaperAI/releases?per_page=10";
/// Only the GitHub API host is allowed for metadata requests.
const API_HOSTS: &[&str] = &["api.github.com"];
/// Hosts GitHub may use for release asset downloads (`browser_download_url`
/// and its redirect targets). Anything else is rejected.
const ASSET_HOSTS: &[&str] = &[
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "github-releases.githubusercontent.com",
];
const MAX_API_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
/// Upper bound for a downloaded installer (the real setup is tens of MB).
const MAX_ASSET_BYTES: u64 = 1024 * 1024 * 1024;
const MAX_REDIRECTS: usize = 5;
const MAX_NOTES_CHARS: usize = 20_000;
const USER_AGENT: &str = concat!("WallpaperAI/", env!("CARGO_PKG_VERSION"));
/// Inno Setup flags for updating an existing installation: `/SILENT` skips
/// the wizard pages while keeping the installation progress window visible,
/// `/SP-` skips the startup prompt, `/NOCANCEL` prevents the progress window
/// from being dismissed before completion, `/NORESTART` avoids a reboot and
/// `/WAIUPDATE=1` tells Setup to relaunch Wallpaper AI after a successful
/// update.
const UPDATE_INSTALLER_ARGS: &str = "/SILENT /SP- /NOCANCEL /NORESTART /WAIUPDATE=1";
/// No flags are passed when no existing installation is found, so Inno Setup
/// opens its normal welcome wizard.
const INTERACTIVE_INSTALLER_ARGS: &str = "";

fn installer_args_for(existing_install: bool) -> &'static str {
    if existing_install {
        UPDATE_INSTALLER_ARGS
    } else {
        INTERACTIVE_INSTALLER_ARGS
    }
}
const API_TIMEOUTS: (i32, i32, i32, i32) = (10_000, 15_000, 20_000, 25_000);
const DOWNLOAD_TIMEOUTS: (i32, i32, i32, i32) = (10_000, 15_000, 20_000, 30_000);
const GUARD_IPC_TIMEOUT: Duration = Duration::from_secs(10);
const CANCEL_IPC_TIMEOUT: Duration = Duration::from_secs(3);

// ===========================================================================
// Public data model (serialized to the frontend)
// ===========================================================================

/// Snapshot sent to the UI by every update command and polled while a check
/// or a download is in progress.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateView {
    pub current_version: String,
    /// `idle` | `checking` | `downloading` | `downloaded` | `installing`
    pub phase: String,
    /// `never` | `up_to_date` | `available` | `no_release` | `error`
    pub check_status: String,
    /// Localized by the frontend: `network`, `rate_limited`, `not_found`,
    /// `http`, `bad_response` (empty when there is no error).
    pub check_error: String,
    pub release: Option<ReleaseView>,
    pub update_available: bool,
    pub downloaded: bool,
    pub downloaded_version: String,
    pub downloaded_file: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub cancelling: bool,
    /// `no_update`, `no_asset`, `busy`, `network`, `checksum`, ...
    pub download_error: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseView {
    pub version: String,
    pub tag: String,
    pub title: String,
    pub notes: String,
    pub published_at: String,
    pub html_url: String,
    pub asset_name: String,
    pub asset_size: u64,
    pub has_asset: bool,
    pub has_checksum: bool,
}

/// Parsed GitHub release (also cached in `updates/state.json`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
struct ReleaseInfo {
    tag: String,
    /// Tag without a leading `v` (e.g. `2.10.0`).
    version: String,
    title: String,
    notes: String,
    published_at: String,
    html_url: String,
    #[serde(default)]
    asset: Option<ReleaseAsset>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
struct ReleaseAsset {
    name: String,
    size: u64,
    url: String,
    /// Expected SHA-256 (lower-case hex) from the GitHub asset `digest`.
    #[serde(default)]
    sha256: Option<String>,
}

/// A verified installer stored under `<app data>/updates`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct DownloadedUpdate {
    version: String,
    tag: String,
    file_name: String,
    size: u64,
    /// Actual SHA-256 (lower-case hex) computed while downloading and
    /// re-checked before installing.
    sha256: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedUpdateState {
    #[serde(default)]
    release: Option<ReleaseInfo>,
    #[serde(default)]
    downloaded: Option<DownloadedUpdate>,
}

// ===========================================================================
// Errors
// ===========================================================================

#[derive(Debug, Clone)]
enum FetchError {
    Network(String),
    Http(u16),
    InvalidUrl(String),
    TooLarge,
    SizeMismatch,
    NotInstaller,
    Checksum,
    Cancelled,
    BadResponse(String),
    Io(String),
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FetchError::Network(message) => write!(f, "network error: {message}"),
            FetchError::Http(status) => write!(f, "HTTP status {status}"),
            FetchError::InvalidUrl(message) => write!(f, "invalid URL: {message}"),
            FetchError::TooLarge => write!(f, "response too large"),
            FetchError::SizeMismatch => write!(f, "size mismatch"),
            FetchError::NotInstaller => write!(f, "downloaded file is not a Windows executable"),
            FetchError::Checksum => write!(f, "SHA-256 checksum mismatch"),
            FetchError::Cancelled => write!(f, "cancelled"),
            FetchError::BadResponse(message) => write!(f, "bad response: {message}"),
            FetchError::Io(message) => write!(f, "i/o error: {message}"),
        }
    }
}

impl FetchError {
    fn code(&self) -> &'static str {
        match self {
            FetchError::Network(_) => "network",
            FetchError::Http(404) => "not_found",
            FetchError::Http(403) | FetchError::Http(429) => "rate_limited",
            FetchError::Http(_) => "http",
            FetchError::InvalidUrl(_) => "invalid_url",
            FetchError::TooLarge => "too_large",
            FetchError::SizeMismatch => "size_mismatch",
            FetchError::NotInstaller => "not_installer",
            FetchError::Checksum => "checksum",
            FetchError::Cancelled => "cancelled",
            FetchError::BadResponse(_) => "bad_response",
            FetchError::Io(_) => "io",
        }
    }
}

fn io_error(error: std::io::Error) -> FetchError {
    FetchError::Io(error.to_string())
}

// ===========================================================================
// Version comparison and GitHub release parsing (pure, unit-tested)
// ===========================================================================

fn normalize_version(raw: &str) -> &str {
    let trimmed = raw.trim();
    trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed)
}

/// Parse `MAJOR.MINOR[.PATCH...][-prerelease][+build]` into numeric components
/// plus an optional pre-release label. Returns `None` for non-numeric tags.
fn parse_version(raw: &str) -> Option<(Vec<u64>, Option<String>)> {
    let normalized = normalize_version(raw);
    if normalized.is_empty() {
        return None;
    }
    let without_build = normalized.split('+').next().unwrap_or(normalized);
    let (core, prerelease) = match without_build.find('-') {
        Some(idx) => (&without_build[..idx], Some(without_build[idx + 1..].to_ascii_lowercase())),
        None => (without_build, None),
    };
    if core.is_empty() {
        return None;
    }
    let mut parts = Vec::new();
    for part in core.split('.') {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        parts.push(part.parse::<u64>().ok()?);
    }
    Some((parts, prerelease))
}

fn compare_versions(a: &str, b: &str) -> Option<CmpOrdering> {
    let (a_parts, a_pre) = parse_version(a)?;
    let (b_parts, b_pre) = parse_version(b)?;
    let len = a_parts.len().max(b_parts.len());
    for i in 0..len {
        let av = a_parts.get(i).copied().unwrap_or(0);
        let bv = b_parts.get(i).copied().unwrap_or(0);
        match av.cmp(&bv) {
            CmpOrdering::Equal => {}
            other => return Some(other),
        }
    }
    match (a_pre, b_pre) {
        (None, None) => Some(CmpOrdering::Equal),
        (Some(_), None) => Some(CmpOrdering::Less),
        (None, Some(_)) => Some(CmpOrdering::Greater),
        (Some(x), Some(y)) => Some(x.cmp(&y)),
    }
}

/// True when `candidate` is a newer release than the running `current`.
fn is_newer_version(candidate: &str, current: &str) -> bool {
    matches!(compare_versions(candidate, current), Some(CmpOrdering::Greater))
}

/// A release asset file name must be a single safe `*.exe` file name with no
/// path components (prevents path traversal and unexpected file types).
fn safe_installer_file_name(name: &str) -> Option<String> {
    if name.is_empty() || name.len() > 120 || name.trim() != name {
        return None;
    }
    if name.contains('/')
        || name.contains('\\')
        || name.contains("..")
        || name.contains(':')
        || name.contains('\0')
    {
        return None;
    }
    if name.chars().any(|c| c.is_control() || c == '"' || c == '<' || c == '>' || c == '|' || c == '?' || c == '*') {
        return None;
    }
    if !name.to_ascii_lowercase().ends_with(".exe") {
        return None;
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return None;
    }
    // Must be exactly one normal path component.
    let mut components = Path::new(name).components();
    match (components.next(), components.next()) {
        (Some(std::path::Component::Normal(_)), None) => Some(name.to_string()),
        _ => None,
    }
}

fn installer_asset_rank(name: &str) -> Option<u8> {
    let lower = name.to_ascii_lowercase();
    if lower == "wallpaperai-setup.exe" {
        Some(0)
    } else if lower.contains("setup") || lower.contains("installer") {
        Some(1)
    } else {
        None
    }
}

/// Extract the expected SHA-256 hex digest from GitHub's `digest` field
/// (`sha256:<64 hex>`). Other algorithms or malformed values are ignored.
fn parse_sha256_digest(value: Option<&Value>) -> Option<String> {
    let raw = value?.as_str()?.trim();
    let (algorithm, hex) = raw.split_once(':')?;
    if !algorithm.eq_ignore_ascii_case("sha256") {
        return None;
    }
    let hex = hex.trim();
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(hex.to_ascii_lowercase())
}

fn asset_from_value(value: &Value) -> Option<(u8, ReleaseAsset)> {
    let raw_name = value.get("name")?.as_str()?;
    let name = safe_installer_file_name(raw_name)?;
    let rank = installer_asset_rank(&name)?;
    let url = value
        .get("browser_download_url")?
        .as_str()?
        .trim()
        .to_string();
    let parsed = parse_https_url(&url).ok()?;
    if !host_allowed(&parsed.host, ASSET_HOSTS) {
        return None;
    }
    let size = value.get("size").and_then(Value::as_u64).unwrap_or(0);
    if size > MAX_ASSET_BYTES {
        return None;
    }
    let sha256 = parse_sha256_digest(value.get("digest"));
    Some((
        rank,
        ReleaseAsset {
            name,
            size,
            url,
            sha256,
        },
    ))
}

fn select_installer_asset(assets: &[Value]) -> Option<ReleaseAsset> {
    let mut best: Option<(u8, usize, ReleaseAsset)> = None;
    for (index, value) in assets.iter().enumerate() {
        let Some((rank, asset)) = asset_from_value(value) else {
            continue;
        };
        let better = match &best {
            Some((best_rank, best_index, _)) => {
                (rank, index) < (*best_rank, *best_index)
            }
            None => true,
        };
        if better {
            best = Some((rank, index, asset));
        }
    }
    best.map(|(_, _, asset)| asset)
}

/// Parse one release object. Drafts and pre-releases are skipped by the caller.
fn parse_release(value: &Value) -> Option<ReleaseInfo> {
    let tag = value.get("tag_name")?.as_str()?.trim().to_string();
    if tag.is_empty() {
        return None;
    }
    let version = normalize_version(&tag).to_string();
    // Only numeric versions can be compared with the running build.
    parse_version(&version)?;
    let title = value
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| tag.clone());
    let notes = value
        .get("body")
        .and_then(Value::as_str)
        .unwrap_or("")
        .chars()
        .take(MAX_NOTES_CHARS)
        .collect::<String>();
    let published_at = value
        .get("published_at")
        .and_then(Value::as_str)
        .or_else(|| value.get("created_at").and_then(Value::as_str))
        .unwrap_or("")
        .to_string();
    let html_url = value
        .get("html_url")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let assets = value
        .get("assets")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let asset = select_installer_asset(assets);
    Some(ReleaseInfo {
        tag,
        version,
        title,
        notes,
        published_at,
        html_url,
        asset,
    })
}

/// Parse the GitHub `/releases` array and pick the newest stable (non-draft,
/// non-prerelease) release. `[]` (no releases yet) yields `Ok(None)`.
fn parse_latest_release(body: &str) -> Result<Option<ReleaseInfo>, String> {
    let value: Value = serde_json::from_str(body).map_err(|e| format!("invalid JSON: {e}"))?;
    let items = value
        .as_array()
        .ok_or_else(|| "expected a JSON array of releases".to_string())?;
    for item in items {
        if item.get("draft").and_then(Value::as_bool).unwrap_or(false) {
            continue;
        }
        if item.get("prerelease").and_then(Value::as_bool).unwrap_or(false) {
            continue;
        }
        if let Some(release) = parse_release(item) {
            return Ok(Some(release));
        }
    }
    Ok(None)
}

// ===========================================================================
// HTTPS URL validation
// ===========================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
struct HttpsUrl {
    host: String,
    /// Path plus optional query string, starting with `/`.
    path: String,
}

fn parse_https_url(raw: &str) -> Result<HttpsUrl, String> {
    let url = raw.trim();
    let bytes = url.as_bytes();
    if bytes.len() < 9 || !bytes[..8].eq_ignore_ascii_case(b"https://") {
        return Err("only https URLs are allowed".into());
    }
    let rest = &url[8..];
    let rest = rest.split('#').next().unwrap_or(rest);
    if rest.bytes().any(|b| b <= 0x20 || b >= 0x7f || b == b'\\') {
        return Err("URL contains unsupported characters".into());
    }
    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.is_empty() || authority.contains('@') || authority.contains(':') {
        return Err("unsupported URL authority".into());
    }
    let host = authority.to_ascii_lowercase();
    if host.is_empty()
        || host.len() > 253
        || host.starts_with('.')
        || host.ends_with('.')
        || host.contains("..")
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
    {
        return Err("unsupported URL host".into());
    }
    Ok(HttpsUrl {
        host,
        path: path.to_string(),
    })
}

fn host_allowed(host: &str, allowed: &[&str]) -> bool {
    allowed
        .iter()
        .any(|entry| entry.eq_ignore_ascii_case(host))
}

fn resolve_redirect(current: &HttpsUrl, location: &str) -> Result<String, String> {
    let location = location.trim();
    if location.is_empty() {
        return Err("empty redirect location".into());
    }
    if location.len() >= 8 && location.as_bytes()[..8].eq_ignore_ascii_case(b"https://") {
        Ok(location.to_string())
    } else if let Some(rest) = location.strip_prefix("//") {
        Ok(format!("https://{rest}"))
    } else if location.starts_with('/') {
        Ok(format!("https://{}{}", current.host, location))
    } else {
        Err("unsupported redirect target".into())
    }
}

// ===========================================================================
// Minimal SHA-256 (streaming, no extra crates)
// ===========================================================================

struct Sha256 {
    state: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_len: u64,
}

impl Sha256 {
    fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            buf: [0u8; 64],
            buf_len: 0,
            total_len: 0,
        }
    }

    fn update(&mut self, mut data: &[u8]) {
        self.total_len = self.total_len.wrapping_add(data.len() as u64);
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                self.compress(&block);
                self.buf_len = 0;
            }
        }
        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            self.compress(&block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    fn finalize(mut self) -> [u8; 32] {
        let bit_len = self.total_len.wrapping_mul(8);
        let pad_len = if self.buf_len < 56 {
            56 - self.buf_len
        } else {
            120 - self.buf_len
        };
        let mut pad = [0u8; 128];
        pad[0] = 0x80;
        self.update(&pad[..pad_len]);
        let len_bytes = bit_len.to_be_bytes();
        self.update(&len_bytes);
        let mut out = [0u8; 32];
        for (idx, word) in self.state.iter().enumerate() {
            out[idx * 4..idx * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    fn finalize_hex(self) -> String {
        let digest = self.finalize();
        let mut out = String::with_capacity(64);
        for byte in digest {
            out.push_str(&format!("{byte:02x}"));
        }
        out
    }

    fn compress(&mut self, block: &[u8; 64]) {
        const K: [u32; 64] = [
            0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
            0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
            0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
            0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
            0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
            0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
            0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
            0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
            0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
            0xc67178f2,
        ];
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }
}

// ===========================================================================
// WinHTTP client (GET only, manual redirect validation, timeouts)
// ===========================================================================

struct WinHandle(*mut c_void);

impl Drop for WinHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: handle created by WinHttpOpen/Connect/OpenRequest.
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

/// Open HTTPS GET stream. Field order keeps the request handle alive longest
/// and closes it first on drop.
struct HttpStream {
    request: WinHandle,
    _connect: WinHandle,
    _session: WinHandle,
    content_length: Option<u64>,
}

fn wide_null(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn registry_install_dir(root: HKEY, view: REG_ROUTINE_FLAGS, value_name: &str) -> Option<PathBuf> {
    let subkey =
        w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{8E9C3B2A-5D1F-4B8E-9A42-7C0E5F1D6B77}_is1");
    let value = wide_null(value_name);
    let flags = RRF_RT_REG_SZ | view;
    let mut size = 0u32;
    // SAFETY: the key/value names are NUL-terminated and the size pointer is valid.
    let status = unsafe {
        RegGetValueW(
            root,
            subkey,
            PCWSTR(value.as_ptr()),
            flags,
            None,
            None,
            Some(&mut size),
        )
    };
    if status != ERROR_SUCCESS || size == 0 {
        return None;
    }
    let mut buffer = vec![0u16; (size as usize + 1) / 2];
    // SAFETY: the buffer is sized from the first call and the size pointer is valid.
    let status = unsafe {
        RegGetValueW(
            root,
            subkey,
            PCWSTR(value.as_ptr()),
            flags,
            None,
            Some(buffer.as_mut_ptr() as *mut c_void),
            Some(&mut size),
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let len = buffer.iter().position(|&ch| ch == 0).unwrap_or(buffer.len());
    let dir = String::from_utf16(&buffer[..len]).ok()?;
    let dir = dir.trim();
    if dir.is_empty() {
        None
    } else {
        Some(PathBuf::from(dir))
    }
}

/// Locate an existing Wallpaper AI installation created by the Inno Setup
/// installer. Returns `None` when only a portable/dev copy is present, in which
/// case the in-app update opens the normal welcome wizard.
fn existing_install_exe() -> Option<PathBuf> {
    const ROOTS: [(HKEY, REG_ROUTINE_FLAGS); 4] = [
        (HKEY_LOCAL_MACHINE, RRF_SUBKEY_WOW6464KEY),
        (HKEY_LOCAL_MACHINE, RRF_SUBKEY_WOW6432KEY),
        (HKEY_CURRENT_USER, RRF_SUBKEY_WOW6464KEY),
        (HKEY_CURRENT_USER, RRF_SUBKEY_WOW6432KEY),
    ];
    for (root, view) in ROOTS {
        for value_name in ["InstallLocation", "Inno Setup: App Path"] {
            if let Some(dir) = registry_install_dir(root, view, value_name) {
                let exe = dir.join("WallpaperAI.exe");
                if exe.is_file() {
                    return Some(exe);
                }
            }
        }
    }
    for var in ["ProgramFiles", "ProgramW6432"] {
        if let Some(dir) = std::env::var_os(var) {
            let exe = PathBuf::from(dir).join("WallpaperAI").join("WallpaperAI.exe");
            if exe.is_file() {
                return Some(exe);
            }
        }
    }
    None
}

fn open_https(
    url: &str,
    allowed_hosts: &[&str],
    accept: Option<&str>,
    timeouts: (i32, i32, i32, i32),
) -> Result<HttpStream, FetchError> {
    let mut current = url.trim().to_string();
    for _hop in 0..=MAX_REDIRECTS {
        let parsed = parse_https_url(&current).map_err(FetchError::InvalidUrl)?;
        if !host_allowed(&parsed.host, allowed_hosts) {
            return Err(FetchError::InvalidUrl(format!(
                "host not allowed: {}",
                parsed.host
            )));
        }
        let agent = wide_null(USER_AGENT);
        // SAFETY: wide string is NUL-terminated and outlives the call.
        let raw_session = unsafe {
            let first = WinHttpOpen(
                PCWSTR(agent.as_ptr()),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            );
            if first.is_null() {
                WinHttpOpen(
                    PCWSTR(agent.as_ptr()),
                    WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                    PCWSTR::null(),
                    PCWSTR::null(),
                    0,
                )
            } else {
                first
            }
        };
        if raw_session.is_null() {
            return Err(FetchError::Network("WinHttpOpen failed".into()));
        }
        let session = WinHandle(raw_session);
        // SAFETY: session handle is valid.
        unsafe {
            if let Err(error) =
                WinHttpSetTimeouts(session.0, timeouts.0, timeouts.1, timeouts.2, timeouts.3)
            {
                tracing::debug!("WinHttpSetTimeouts failed: {error}");
            }
        }
        let host = wide_null(&parsed.host);
        // SAFETY: session handle and NUL-terminated host are valid.
        let raw_connect = unsafe { WinHttpConnect(session.0, PCWSTR(host.as_ptr()), 443, 0) };
        if raw_connect.is_null() {
            return Err(FetchError::Network("WinHttpConnect failed".into()));
        }
        let connect = WinHandle(raw_connect);
        let verb = wide_null("GET");
        let path = wide_null(&parsed.path);
        // SAFETY: connect handle and NUL-terminated strings are valid.
        let raw_request = unsafe {
            WinHttpOpenRequest(
                connect.0,
                PCWSTR(verb.as_ptr()),
                PCWSTR(path.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                WINHTTP_FLAG_SECURE,
            )
        };
        if raw_request.is_null() {
            return Err(FetchError::Network("WinHttpOpenRequest failed".into()));
        }
        let request = WinHandle(raw_request);
        // Follow redirects manually so every hop can be validated.
        let policy: u32 = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
        // SAFETY: pointer to a live u32 with explicit length.
        unsafe {
            let _ = WinHttpSetOption(
                Some(request.0 as *const c_void),
                WINHTTP_OPTION_REDIRECT_POLICY,
                Some(std::slice::from_raw_parts(
                    &policy as *const u32 as *const u8,
                    std::mem::size_of::<u32>(),
                )),
            );
        }
        let header_text = match accept {
            Some(value) => format!("Accept: {value}\r\n"),
            None => String::new(),
        };
        let headers: Vec<u16> = header_text.encode_utf16().collect();
        let header_slice = if headers.is_empty() {
            None
        } else {
            Some(headers.as_slice())
        };
        // SAFETY: request handle is valid; header slice lives across the calls.
        let send_result = unsafe {
            WinHttpSendRequest(request.0, header_slice, None, 0, 0, 0)
                .and_then(|_| WinHttpReceiveResponse(request.0, std::ptr::null_mut()))
        };
        if let Err(error) = send_result {
            return Err(FetchError::Network(format!("request failed: {error}")));
        }
        let status = query_status(request.0)?;
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let location = query_header_string(request.0, WINHTTP_QUERY_LOCATION)
                .ok_or_else(|| FetchError::Network("redirect without Location header".into()))?;
            let next = resolve_redirect(&parsed, &location).map_err(FetchError::InvalidUrl)?;
            current = next;
            // request, connect and session handles drop at the end of the loop
            // iteration (request first) before the next hop is opened.
            continue;
        }
        if status != 200 {
            return Err(FetchError::Http(status));
        }
        let content_length = query_content_length(request.0);
        return Ok(HttpStream {
            request,
            _connect: connect,
            _session: session,
            content_length,
        });
    }
    Err(FetchError::InvalidUrl("too many redirects".into()))
}

fn query_status(request: *mut c_void) -> Result<u16, FetchError> {
    let mut status: u32 = 0;
    let mut len: u32 = std::mem::size_of::<u32>() as u32;
    let mut index: u32 = 0;
    // SAFETY: numeric status query writes one u32 into `status`.
    let result = unsafe {
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            w!(""),
            Some(&mut status as *mut u32 as *mut c_void),
            &mut len,
            &mut index,
        )
    };
    result.map_err(|e| FetchError::Network(format!("status query failed: {e}")))?;
    Ok(status as u16)
}

fn query_header_string(request: *mut c_void, info_level: u32) -> Option<String> {
    let mut buf = vec![0u16; 8192];
    let mut len: u32 = (buf.len() * 2) as u32;
    let mut index: u32 = 0;
    // SAFETY: buffer and length are consistent.
    let result = unsafe {
        WinHttpQueryHeaders(
            request,
            info_level,
            w!(""),
            Some(buf.as_mut_ptr() as *mut c_void),
            &mut len,
            &mut index,
        )
    };
    result.ok()?;
    let max_chars = ((len as usize) / 2).min(buf.len());
    let end = buf.iter().position(|&c| c == 0).unwrap_or(max_chars);
    Some(String::from_utf16_lossy(&buf[..end]))
}

fn query_content_length(request: *mut c_void) -> Option<u64> {
    let mut value: u32 = 0;
    let mut len: u32 = std::mem::size_of::<u32>() as u32;
    let mut index: u32 = 0;
    // SAFETY: numeric content-length query writes one u32 into `value`.
    let result = unsafe {
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
            w!(""),
            Some(&mut value as *mut u32 as *mut c_void),
            &mut len,
            &mut index,
        )
    };
    result.ok().map(|_| value as u64)
}

fn query_data_available(request: *mut c_void) -> Result<u32, FetchError> {
    let mut available: u32 = 0;
    // SAFETY: request handle is valid.
    unsafe { WinHttpQueryDataAvailable(request, &mut available) }
        .map_err(|e| FetchError::Network(format!("read failed: {e}")))?;
    Ok(available)
}

fn read_data(request: *mut c_void, buf: &mut [u8]) -> Result<usize, FetchError> {
    let mut read: u32 = 0;
    // SAFETY: buffer pointer and length match.
    unsafe {
        WinHttpReadData(
            request,
            buf.as_mut_ptr() as *mut c_void,
            buf.len() as u32,
            &mut read,
        )
    }
    .map_err(|e| FetchError::Network(format!("read failed: {e}")))?;
    Ok(read as usize)
}

fn fetch_body(
    url: &str,
    allowed_hosts: &[&str],
    accept: Option<&str>,
    max_bytes: usize,
) -> Result<Vec<u8>, FetchError> {
    let stream = open_https(url, allowed_hosts, accept, API_TIMEOUTS)?;
    if let Some(length) = stream.content_length {
        if length > max_bytes as u64 {
            return Err(FetchError::TooLarge);
        }
    }
    let mut out = Vec::new();
    let mut buf = vec![0u8; 32 * 1024];
    loop {
        let available = query_data_available(stream.request.0)?;
        if available == 0 {
            break;
        }
        let want = (available as usize).min(buf.len());
        let read = read_data(stream.request.0, &mut buf[..want])?;
        if read == 0 {
            break;
        }
        out.extend_from_slice(&buf[..read]);
        if out.len() > max_bytes {
            return Err(FetchError::TooLarge);
        }
    }
    Ok(out)
}

fn fetch_latest_release() -> Result<Option<ReleaseInfo>, FetchError> {
    let body = fetch_body(
        RELEASES_URL,
        API_HOSTS,
        Some("application/vnd.github+json"),
        MAX_API_RESPONSE_BYTES,
    )?;
    let text = String::from_utf8_lossy(&body);
    parse_latest_release(&text).map_err(FetchError::BadResponse)
}

// ===========================================================================
// Download / verification of the installer
// ===========================================================================

fn updates_dir() -> PathBuf {
    user_data_dir().join("updates")
}

fn state_file(dir: &Path) -> PathBuf {
    dir.join("state.json")
}

/// Safe path of a downloaded installer inside `dir`. Never trusts the stored
/// file name to escape the updates folder.
fn installer_path(dir: &Path, file_name: &str) -> Option<PathBuf> {
    let safe = safe_installer_file_name(file_name)?;
    Some(dir.join(safe))
}

fn remove_downloaded_file(dir: &Path, downloaded: &DownloadedUpdate) {
    if let Some(path) = installer_path(dir, &downloaded.file_name) {
        if let Err(error) = fs::remove_file(&path) {
            if error.kind() != std::io::ErrorKind::NotFound {
                tracing::warn!(
                    "Failed to remove update file {}: {error}",
                    path.display()
                );
            }
        }
    }
}

fn load_persisted(dir: &Path) -> PersistedUpdateState {
    let path = state_file(dir);
    let Ok(bytes) = fs::read(&path) else {
        return PersistedUpdateState::default();
    };
    match serde_json::from_slice::<PersistedUpdateState>(&bytes) {
        Ok(state) => state,
        Err(error) => {
            tracing::warn!("Ignoring corrupt update state {}: {error}", path.display());
            PersistedUpdateState::default()
        }
    }
}

fn persist_parts(dir: &Path, state: &PersistedUpdateState) {
    let _ = fs::create_dir_all(dir);
    let json = match serde_json::to_vec_pretty(state) {
        Ok(json) => json,
        Err(error) => {
            tracing::warn!("Failed to serialize update state: {error}");
            return;
        }
    };
    let tmp = dir.join("state.json.tmp");
    let target = state_file(dir);
    if let Err(error) = fs::write(&tmp, &json) {
        tracing::warn!("Failed to write update state: {error}");
        return;
    }
    let _ = fs::remove_file(&target);
    if let Err(error) = fs::rename(&tmp, &target) {
        tracing::warn!("Failed to store update state: {error}");
    }
}

fn persist_inner(dir: &Path, inner: &UpdateInner) {
    let state = PersistedUpdateState {
        release: inner.release.clone(),
        downloaded: inner.downloaded.clone(),
    };
    persist_parts(dir, &state);
}

fn file_has_size(path: &Path, size: u64) -> bool {
    fs::metadata(path).map(|meta| meta.is_file() && meta.len() == size).unwrap_or(false)
}

fn check_pe_header(path: &Path) -> Result<bool, FetchError> {
    let mut file = File::open(path).map_err(io_error)?;
    let mut magic = [0u8; 2];
    match file.read_exact(&mut magic) {
        Ok(()) => Ok(&magic == b"MZ"),
        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => Ok(false),
        Err(error) => Err(io_error(error)),
    }
}

/// Re-verify a downloaded installer before launching it: size, PE header and
/// SHA-256 must still match what was recorded after the verified download.
fn verify_downloaded_file(path: &Path, downloaded: &DownloadedUpdate) -> Result<(), String> {
    let meta = fs::metadata(path).map_err(|e| io_error(e).code().to_string())?;
    if !meta.is_file() || meta.len() != downloaded.size {
        return Err("size_mismatch".into());
    }
    if !check_pe_header(path).map_err(|e| e.code().to_string())? {
        return Err("not_installer".into());
    }
    let mut file = File::open(path).map_err(|e| io_error(e).code().to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 128 * 1024];
    loop {
        let read = file.read(&mut buf).map_err(|e| io_error(e).code().to_string())?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
    }
    let actual = hasher.finalize_hex();
    if !actual.eq_ignore_ascii_case(&downloaded.sha256) {
        return Err("checksum".into());
    }
    Ok(())
}

/// Deletes `<file>.part` unless disarmed after a successful rename.
struct PartGuard {
    path: PathBuf,
    armed: bool,
}

impl PartGuard {
    fn new(path: PathBuf) -> Self {
        Self { path, armed: true }
    }
}

impl Drop for PartGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn download_installer(
    dir: &Path,
    release: &ReleaseInfo,
    asset: &ReleaseAsset,
    cancel: &AtomicBool,
    progress: &dyn Fn(u64, u64),
) -> Result<DownloadedUpdate, FetchError> {
    let file_name = safe_installer_file_name(&asset.name).ok_or_else(|| {
        FetchError::BadResponse(format!("unsafe installer file name: {}", asset.name))
    })?;
    let expected = if asset.size > 0 {
        if asset.size > MAX_ASSET_BYTES {
            return Err(FetchError::TooLarge);
        }
        Some(asset.size)
    } else {
        None
    };
    fs::create_dir_all(dir).map_err(io_error)?;
    let final_path = dir.join(&file_name);
    let part_path = dir.join(format!("{file_name}.part"));
    let _ = fs::remove_file(&part_path);

    let stream = open_https(&asset.url, ASSET_HOSTS, None, DOWNLOAD_TIMEOUTS)?;
    let total = expected
        .or(stream.content_length)
        .filter(|size| *size > 0)
        .unwrap_or(0);
    if total > MAX_ASSET_BYTES {
        return Err(FetchError::TooLarge);
    }
    let part_guard = PartGuard::new(part_path.clone());
    let file = File::create(&part_path).map_err(io_error)?;
    let mut writer = BufWriter::with_capacity(256 * 1024, file);
    let mut hasher = Sha256::new();
    let mut written: u64 = 0;
    let mut buf = vec![0u8; 64 * 1024];
    progress(0, total);
    loop {
        if cancel.load(AtomicOrdering::SeqCst) {
            return Err(FetchError::Cancelled);
        }
        let available = query_data_available(stream.request.0)?;
        if available == 0 {
            break;
        }
        let want = (available as usize).min(buf.len());
        let read = read_data(stream.request.0, &mut buf[..want])?;
        if read == 0 {
            break;
        }
        written += read as u64;
        if let Some(limit) = expected {
            if written > limit {
                return Err(FetchError::SizeMismatch);
            }
        }
        if written > MAX_ASSET_BYTES {
            return Err(FetchError::TooLarge);
        }
        hasher.update(&buf[..read]);
        writer.write_all(&buf[..read]).map_err(io_error)?;
        progress(written, total);
    }
    if cancel.load(AtomicOrdering::SeqCst) {
        return Err(FetchError::Cancelled);
    }
    if let Some(limit) = expected {
        if written != limit {
            return Err(FetchError::SizeMismatch);
        }
    }
    if written == 0 {
        return Err(FetchError::BadResponse("empty installer".into()));
    }
    writer.flush().map_err(io_error)?;
    // Close the file before inspecting/renaming it.
    drop(writer);
    if !check_pe_header(&part_path)? {
        return Err(FetchError::NotInstaller);
    }
    let sha256 = hasher.finalize_hex();
    if let Some(expected_sha) = &asset.sha256 {
        if !sha256.eq_ignore_ascii_case(expected_sha) {
            return Err(FetchError::Checksum);
        }
    }
    if final_path.exists() {
        let _ = fs::remove_file(&final_path);
    }
    fs::rename(&part_path, &final_path).map_err(io_error)?;
    drop(part_guard); // part was renamed; disarm and remove any leftover
    // `PartGuard::drop` would try to remove the old `.part` path (already
    // renamed away), which is harmless.
    Ok(DownloadedUpdate {
        version: release.version.clone(),
        tag: release.tag.clone(),
        file_name,
        size: written,
        sha256,
    })
}

// ===========================================================================
// Update manager (shared state + worker threads)
// ===========================================================================

#[derive(Default)]
struct UpdateInner {
    release: Option<ReleaseInfo>,
    downloaded: Option<DownloadedUpdate>,
    check_status: String,
    check_error: String,
    checking: bool,
    downloading: bool,
    cancelling: bool,
    download_error: String,
    downloaded_bytes: u64,
    total_bytes: u64,
    installing: bool,
    cancel_flag: Option<Arc<AtomicBool>>,
}

#[derive(Clone)]
pub struct UpdateManager {
    inner: Arc<Mutex<UpdateInner>>,
    dir: PathBuf,
}

impl UpdateManager {
    pub fn new() -> Self {
        Self::with_dir(updates_dir())
    }

    fn with_dir(dir: PathBuf) -> Self {
        let persisted = load_persisted(&dir);
        let mut inner = UpdateInner {
            release: persisted.release,
            downloaded: persisted.downloaded,
            check_status: "never".into(),
            ..UpdateInner::default()
        };
        // Drop an installer that is missing, truncated or no longer newer than
        // the running build (for example after a successful update).
        let mut changed = false;
        if let Some(downloaded) = inner.downloaded.clone() {
            let valid_path = installer_path(&dir, &downloaded.file_name)
                .map(|path| file_has_size(&path, downloaded.size))
                .unwrap_or(false);
            if !valid_path || !is_newer_version(&downloaded.version, VERSION) {
                remove_downloaded_file(&dir, &downloaded);
                inner.downloaded = None;
                changed = true;
            }
        }
        if let (Some(release), Some(downloaded)) = (&inner.release, &inner.downloaded) {
            if release.version != downloaded.version {
                remove_downloaded_file(&dir, downloaded);
                inner.downloaded = None;
                changed = true;
            }
        }
        match &inner.release {
            Some(release) => {
                inner.check_status = if is_newer_version(&release.version, VERSION) {
                    "available".into()
                } else {
                    "up_to_date".into()
                };
            }
            None => {
                if inner.downloaded.is_some() {
                    inner.check_status = "available".into();
                }
            }
        }
        if changed {
            persist_inner(&dir, &inner);
        }
        Self {
            inner: Arc::new(Mutex::new(inner)),
            dir,
        }
    }

    fn view_locked(&self, inner: &UpdateInner) -> UpdateView {
        let update_available = match &inner.release {
            Some(release) => is_newer_version(&release.version, VERSION),
            None => inner
                .downloaded
                .as_ref()
                .map(|downloaded| is_newer_version(&downloaded.version, VERSION))
                .unwrap_or(false),
        };
        let phase = if inner.installing {
            "installing"
        } else if inner.checking {
            "checking"
        } else if inner.downloading {
            "downloading"
        } else if inner.downloaded.is_some() {
            "downloaded"
        } else {
            "idle"
        };
        let (downloaded_bytes, total_bytes) = if inner.downloading {
            (inner.downloaded_bytes, inner.total_bytes)
        } else if let Some(downloaded) = &inner.downloaded {
            (downloaded.size, downloaded.size)
        } else {
            (0, 0)
        };
        let mut check_status = inner.check_status.clone();
        if check_status == "never" && inner.downloaded.is_some() {
            check_status = "available".into();
        }
        UpdateView {
            current_version: VERSION.to_string(),
            phase: phase.to_string(),
            check_status,
            check_error: inner.check_error.clone(),
            release: inner.release.as_ref().map(release_view),
            update_available,
            downloaded: inner.downloaded.is_some(),
            downloaded_version: inner
                .downloaded
                .as_ref()
                .map(|d| d.version.clone())
                .unwrap_or_default(),
            downloaded_file: inner
                .downloaded
                .as_ref()
                .map(|d| d.file_name.clone())
                .unwrap_or_default(),
            downloaded_bytes,
            total_bytes,
            cancelling: inner.cancelling,
            download_error: inner.download_error.clone(),
        }
    }

    fn view_json(&self, view: &UpdateView) -> Value {
        match serde_json::to_value(view) {
            Ok(value) => value,
            Err(error) => {
                tracing::error!("Failed to serialize update view: {error}");
                Value::Null
            }
        }
    }

    fn snapshot(&self) -> Value {
        let inner = self.inner.lock().unwrap();
        let view = self.view_locked(&inner);
        self.view_json(&view)
    }

    fn start_check(&self) -> Value {
        let started = {
            let mut inner = self.inner.lock().unwrap();
            if inner.checking || inner.downloading || inner.installing {
                false
            } else {
                inner.checking = true;
                inner.check_error.clear();
                true
            }
        };
        if started {
            let worker = self.clone();
            let spawn_result = std::thread::Builder::new()
                .name("wallpaper-update-check".into())
                .spawn(move || {
                    let result = fetch_latest_release();
                    worker.finish_check(result);
                });
            if let Err(error) = spawn_result {
                tracing::warn!("Failed to start update check thread: {error}");
                let mut inner = self.inner.lock().unwrap();
                inner.checking = false;
                inner.check_error = "network".into();
                inner.check_status = "error".into();
            }
        }
        self.snapshot()
    }

    fn finish_check(&self, result: Result<Option<ReleaseInfo>, FetchError>) {
        let mut inner = self.inner.lock().unwrap();
        inner.checking = false;
        match result {
            Ok(Some(release)) => {
                let newer = is_newer_version(&release.version, VERSION);
                inner.check_error.clear();
                inner.check_status = if newer {
                    "available".into()
                } else {
                    "up_to_date".into()
                };
                let stale = inner
                    .downloaded
                    .as_ref()
                    .map(|downloaded| {
                        downloaded.version != release.version
                            || !is_newer_version(&downloaded.version, VERSION)
                    })
                    .unwrap_or(false);
                if stale {
                    if let Some(old) = inner.downloaded.take() {
                        remove_downloaded_file(&self.dir, &old);
                    }
                }
                inner.release = Some(release);
            }
            Ok(None) => {
                inner.check_error.clear();
                // A previously downloaded installer stays installable even if
                // the release list is temporarily empty.
                inner.check_status = if inner.downloaded.is_some() {
                    "available".into()
                } else {
                    "no_release".into()
                };
                inner.release = None;
            }
            Err(error) => {
                if error.code() == "cancelled" {
                    return;
                }
                tracing::warn!("Update check failed: {error}");
                inner.check_error = error.code().to_string();
                inner.check_status = "error".into();
            }
        }
        persist_inner(&self.dir, &inner);
    }

    fn start_download(&self) -> Value {
        let (release, asset, cancel) = {
            let mut inner = self.inner.lock().unwrap();
            if inner.checking || inner.downloading || inner.installing || inner.downloaded.is_some()
            {
                let view = self.view_locked(&inner);
                return self.view_json(&view);
            }
            inner.download_error.clear();
            let release = match &inner.release {
                Some(release) if is_newer_version(&release.version, VERSION) => release.clone(),
                _ => {
                    inner.download_error = "no_update".into();
                    let view = self.view_locked(&inner);
                    return self.view_json(&view);
                }
            };
            let Some(asset) = release.asset.clone() else {
                inner.download_error = "no_asset".into();
                let view = self.view_locked(&inner);
                return self.view_json(&view);
            };
            let cancel = Arc::new(AtomicBool::new(false));
            inner.downloading = true;
            inner.cancelling = false;
            inner.downloaded_bytes = 0;
            inner.total_bytes = asset.size;
            inner.cancel_flag = Some(cancel.clone());
            (release, asset, cancel)
        };

        let mgr = self.clone();
        let spawn_result = std::thread::Builder::new()
            .name("wallpaper-update-download".into())
            .spawn(move || {
                let dir = mgr.dir.clone();
                let progress_mgr = mgr.clone();
                let progress = move |done: u64, total: u64| {
                    if let Ok(mut inner) = progress_mgr.inner.lock() {
                        inner.downloaded_bytes = done;
                        if total > 0 {
                            inner.total_bytes = total;
                        }
                    }
                };
                let result = download_installer(&dir, &release, &asset, &cancel, &progress);
                mgr.finish_download(result);
            });
        if let Err(error) = spawn_result {
            tracing::warn!("Failed to start update download thread: {error}");
            let mut inner = self.inner.lock().unwrap();
            inner.downloading = false;
            inner.cancelling = false;
            inner.cancel_flag = None;
            inner.download_error = "thread".into();
            persist_inner(&self.dir, &inner);
        }
        self.snapshot()
    }

    fn finish_download(&self, result: Result<DownloadedUpdate, FetchError>) {
        let mut inner = self.inner.lock().unwrap();
        inner.downloading = false;
        inner.cancelling = false;
        inner.cancel_flag = None;
        inner.downloaded_bytes = 0;
        match result {
            Ok(downloaded) => {
                tracing::info!(
                    "Update {} downloaded and verified ({} bytes)",
                    downloaded.version,
                    downloaded.size
                );
                inner.download_error.clear();
                inner.total_bytes = downloaded.size;
                inner.downloaded = Some(downloaded);
            }
            Err(FetchError::Cancelled) => {
                inner.download_error.clear();
                if inner.downloaded.is_none() {
                    inner.total_bytes = 0;
                }
            }
            Err(error) => {
                tracing::warn!("Update download failed: {error}");
                inner.download_error = error.code().to_string();
                if inner.downloaded.is_none() {
                    inner.total_bytes = 0;
                }
            }
        }
        persist_inner(&self.dir, &inner);
    }

    fn cancel_download(&self) -> Value {
        {
            let mut inner = self.inner.lock().unwrap();
            if inner.downloading {
                if let Some(flag) = &inner.cancel_flag {
                    flag.store(true, AtomicOrdering::SeqCst);
                    inner.cancelling = true;
                }
            }
        }
        self.snapshot()
    }

    fn discard(&self) -> Value {
        let mut inner = self.inner.lock().unwrap();
        if inner.downloading || inner.installing {
            inner.download_error = "busy".into();
            let view = self.view_locked(&inner);
            return self.view_json(&view);
        }
        if let Some(downloaded) = inner.downloaded.take() {
            remove_downloaded_file(&self.dir, &downloaded);
        }
        inner.download_error.clear();
        inner.downloaded_bytes = 0;
        inner.total_bytes = 0;
        persist_inner(&self.dir, &inner);
        let view = self.view_locked(&inner);
        self.view_json(&view)
    }

    fn reset_installing(&self) {
        self.inner.lock().unwrap().installing = false;
    }
}

fn release_view(release: &ReleaseInfo) -> ReleaseView {
    ReleaseView {
        version: release.version.clone(),
        tag: release.tag.clone(),
        title: release.title.clone(),
        notes: release.notes.clone(),
        published_at: release.published_at.clone(),
        html_url: release.html_url.clone(),
        asset_name: release
            .asset
            .as_ref()
            .map(|asset| asset.name.clone())
            .unwrap_or_default(),
        asset_size: release.asset.as_ref().map(|asset| asset.size).unwrap_or(0),
        has_asset: release.asset.is_some(),
        has_checksum: release
            .asset
            .as_ref()
            .map(|asset| asset.sha256.is_some())
            .unwrap_or(false),
    }
}

// ===========================================================================
// Tauri commands
// ===========================================================================

#[tauri::command]
pub fn update_status(manager: State<'_, UpdateManager>) -> Value {
    manager.snapshot()
}

#[tauri::command]
pub fn update_check(manager: State<'_, UpdateManager>) -> Value {
    manager.start_check()
}

#[tauri::command]
pub fn update_download(manager: State<'_, UpdateManager>) -> Value {
    manager.start_download()
}

#[tauri::command]
pub fn update_cancel_download(manager: State<'_, UpdateManager>) -> Value {
    manager.cancel_download()
}

#[tauri::command]
pub fn update_discard(manager: State<'_, UpdateManager>) -> Value {
    manager.discard()
}

fn install_failure(code: &str) -> Value {
    json!({ "installed": false, "error": code })
}

/// Launch the downloaded installer elevated (UAC). Uses `ShellExecuteW
/// "runas"` because the Inno Setup installer requires administrator rights;
/// `Command::spawn` would fail with `ERROR_ELEVATION_REQUIRED` when the GUI
/// runs unelevated. `args` selects between the visible-progress update mode
/// and the normal welcome wizard.
fn launch_installer_elevated(path: &Path, dir: &Path, args: &str) -> Result<(), &'static str> {
    let verb = wide_null("runas");
    let file = wide_null(&path.to_string_lossy());
    let params = wide_null(args);
    let cwd = wide_null(&dir.to_string_lossy());
    // SAFETY: all strings are NUL-terminated and live across the call.
    let result = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(file.as_ptr()),
            PCWSTR(params.as_ptr()),
            PCWSTR(cwd.as_ptr()),
            SW_SHOWNORMAL,
        )
    };
    let code = result.0 as isize;
    if code > 32 {
        Ok(())
    } else {
        tracing::warn!("ShellExecuteW(runas) failed with code {code}");
        Err(match code {
            2 => "file_missing",
            5 => "elevation_cancelled",
            _ => "launch_failed",
        })
    }
}

/// Explicit user action: install the downloaded update now. The backend
/// re-verifies the file and asks the service for the install guard, which
/// atomically checks and locks scheduling/generation. If blocked, the
/// downloaded installer is kept so the user can retry later.
#[tauri::command]
pub async fn update_install(app: AppHandle, manager: State<'_, UpdateManager>) -> Result<Value, String> {
    let mgr = manager.inner().clone();
    let prepared = {
        let mut inner = mgr.inner.lock().unwrap();
        if inner.installing {
            return Ok(install_failure("busy"));
        }
        if inner.downloading {
            return Ok(install_failure("downloading"));
        }
        let Some(downloaded) = inner.downloaded.clone() else {
            return Ok(install_failure("not_downloaded"));
        };
        let Some(path) = installer_path(&mgr.dir, &downloaded.file_name) else {
            inner.downloaded = None;
            persist_inner(&mgr.dir, &inner);
            return Ok(install_failure("file_missing"));
        };
        if !file_has_size(&path, downloaded.size) {
            remove_downloaded_file(&mgr.dir, &downloaded);
            inner.downloaded = None;
            persist_inner(&mgr.dir, &inner);
            return Ok(install_failure("file_missing"));
        }
        inner.installing = true;
        inner.download_error.clear();
        (downloaded, path)
    };
    let (downloaded, path) = prepared;

    // Re-hash the installer off the async runtime before touching the guard.
    let verify_path = path.clone();
    let verify_downloaded = downloaded.clone();
    let verify_result = tauri::async_runtime::spawn_blocking(move || {
        verify_downloaded_file(&verify_path, &verify_downloaded)
    })
    .await;
    let verify_error = match verify_result {
        Ok(Ok(())) => None,
        Ok(Err(code)) => Some(code),
        Err(error) => Some(error.to_string()),
    };
    if let Some(code) = verify_error {
        tracing::warn!("Downloaded update failed verification before install: {code}");
        let mut inner = mgr.inner.lock().unwrap();
        inner.installing = false;
        if let Some(old) = inner.downloaded.take() {
            remove_downloaded_file(&mgr.dir, &old);
        }
        persist_inner(&mgr.dir, &inner);
        return Ok(install_failure(&code));
    }

    // Ask the service for the guard and take the install lock atomically.
    let guard = match wallpaper_ipc::request_timeout(
        &Request::UpdateInstallGuard { lock: true },
        GUARD_IPC_TIMEOUT,
    )
    .await
    {
        Ok(Response::UpdateInstallGuard { guard }) => guard,
        Ok(Response::Error { code, message }) => {
            tracing::warn!("Service refused the update install guard: {code}: {message}");
            mgr.reset_installing();
            return Ok(install_failure("service_unavailable"));
        }
        Ok(other) => {
            tracing::warn!("Unexpected service response to update install guard: {other:?}");
            mgr.reset_installing();
            return Ok(install_failure("service_unavailable"));
        }
        Err(error) => {
            tracing::warn!("Update install guard request failed: {error}");
            mgr.reset_installing();
            return Ok(install_failure("service_unavailable"));
        }
    };
    if !guard.allowed {
        mgr.reset_installing();
        tracing::info!(
            "Update install blocked by guard: reason={} detail={} minutes={:?}",
            guard.reason,
            guard.detail,
            guard.minutes_until_run
        );
        return Ok(json!({
            "installed": false,
            "error": "blocked",
            "reason": guard.reason,
            "minutesUntilRun": guard.minutes_until_run,
            "detail": guard.detail,
        }));
    }

    let installer_mode = if let Some(exe) = existing_install_exe() {
        tracing::info!(
            "Existing Wallpaper AI installation found at {}; showing installer progress",
            exe.display()
        );
        "update"
    } else {
        tracing::info!(
            "No existing Wallpaper AI installation found; opening the installer welcome wizard"
        );
        "welcome"
    };
    let installer_args = installer_args_for(installer_mode == "update");
    match launch_installer_elevated(&path, &mgr.dir, installer_args) {
        Ok(()) => {
            tracing::info!(
                "Update installer launched (mode={installer_mode}, args={installer_args:?}): {}",
                path.display()
            );
            let app_for_exit = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Some(state) = app_for_exit.try_state::<crate::AppState>() {
                    state.quitting.store(true, AtomicOrdering::SeqCst);
                }
                // Let the command response reach the UI, unload the inference
                // model, then exit so the installer can replace the binaries.
                let _ = tauri::async_runtime::spawn_blocking(|| {
                    std::thread::sleep(Duration::from_millis(350));
                })
                .await;
                crate::release_memory(crate::RELEASE_MEMORY_TIMEOUT).await;
                app_for_exit.exit(0);
            });
            Ok(json!({ "installed": true, "mode": installer_mode }))
        }
        Err(code) => {
            tracing::warn!("Failed to launch update installer: {code}");
            let _ = wallpaper_ipc::request_timeout(
                &Request::CancelUpdateInstall,
                CANCEL_IPC_TIMEOUT,
            )
            .await;
            mgr.reset_installing();
            Ok(install_failure(code))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let n = COUNTER.fetch_add(1, AtomicOrdering::SeqCst);
            let dir = std::env::temp_dir().join(format!(
                "wallpaperai-update-test-{}-{tag}-{n}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn sha256_hex(data: &[u8]) -> String {
        let mut hasher = Sha256::new();
        hasher.update(data);
        hasher.finalize_hex()
    }

    #[test]
    fn sha256_known_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn sha256_streaming_matches_one_shot() {
        let data: Vec<u8> = (0..10_000u32).map(|i| (i * 37 % 251) as u8).collect();
        let mut hasher = Sha256::new();
        for chunk in data.chunks(113) {
            hasher.update(chunk);
        }
        assert_eq!(hasher.finalize_hex(), sha256_hex(&data));
        // 55/56/64 byte block boundaries, fed in two uneven updates.
        for len in [55usize, 56, 57, 63, 64, 65, 119, 120, 128] {
            let bytes = vec![b'a'; len];
            let mut hasher = Sha256::new();
            hasher.update(&bytes[..len / 3]);
            hasher.update(&bytes[len / 3..]);
            assert_eq!(hasher.finalize_hex(), sha256_hex(&bytes));
        }
    }

    #[test]
    fn version_comparison() {
        assert!(is_newer_version("2.10.0", "2.9.0"));
        assert!(is_newer_version("v2.9.1", "2.9.0"));
        assert!(is_newer_version("3.0.0", "2.9.0"));
        assert!(is_newer_version("2.9.0.1", "2.9.0"));
        assert!(is_newer_version("2.9", "2.8.9"));
        assert!(!is_newer_version("2.9.0", "2.9.0"));
        assert!(!is_newer_version("2.8.9", "2.9.0"));
        assert!(!is_newer_version("2.9.0-beta.1", "2.9.0"));
        assert!(is_newer_version("2.9.0", "2.9.0-beta.1"));
        assert!(!is_newer_version("not-a-version", "2.9.0"));
        assert!(!is_newer_version("2.9.0", "garbage"));
        assert_eq!(compare_versions("2.09.0", "2.9.0"), Some(CmpOrdering::Equal));
        assert_eq!(normalize_version(" V2.10.0 "), "2.10.0");
        assert_eq!(normalize_version("v2.10.0"), "2.10.0");
    }

    #[test]
    fn safe_installer_names_reject_traversal_and_other_files() {
        assert_eq!(
            safe_installer_file_name("WallpaperAI-Setup.exe").as_deref(),
            Some("WallpaperAI-Setup.exe")
        );
        assert!(safe_installer_file_name("../WallpaperAI-Setup.exe").is_none());
        assert!(safe_installer_file_name("..\\evil.exe").is_none());
        assert!(safe_installer_file_name("sub/dir/setup.exe").is_none());
        assert!(safe_installer_file_name("C:setup.exe").is_none());
        assert!(safe_installer_file_name("setup.msi").is_none());
        assert!(safe_installer_file_name("setup.exe ").is_none());
        assert!(safe_installer_file_name("").is_none());
        assert!(safe_installer_file_name("bad\"name.exe").is_none());
    }

    #[test]
    fn url_validation_and_host_allowlist() {
        let parsed = parse_https_url(
            "https://github.com/argenalmaz00/WallpaperAI/releases/download/v2.10.0/WallpaperAI-Setup.exe",
        )
        .unwrap();
        assert_eq!(parsed.host, "github.com");
        assert!(parsed.path.starts_with("/argenalmaz00/WallpaperAI/releases/download/"));
        assert!(host_allowed(&parsed.host, ASSET_HOSTS));
        assert!(!host_allowed(&parsed.host, API_HOSTS));

        assert!(parse_https_url("http://github.com/x").is_err());
        assert!(parse_https_url("https://evil.com/x").map(|u| host_allowed(&u.host, ASSET_HOSTS)) == Ok(false));
        // Look-alike hosts and userinfo tricks must not pass the allowlist.
        for bad in [
            "https://github.com.evil.example/x",
            "https://evilgithub.com/x",
            "https://github.com@evil.example/x",
            "https://github.com:443/x",
            "https://github.com/x y",
            "https://github.com\\@evil.example/x",
            "ftp://github.com/x",
        ] {
            let allowed = parse_https_url(bad)
                .map(|u| host_allowed(&u.host, ASSET_HOSTS) || host_allowed(&u.host, API_HOSTS))
                .unwrap_or(false);
            assert!(!allowed, "should reject {bad}");
        }
        let upper = parse_https_url("HTTPS://Objects.GitHubUserContent.com/foo").unwrap();
        assert_eq!(upper.host, "objects.githubusercontent.com");
        assert!(host_allowed(&upper.host, ASSET_HOSTS));
        assert_eq!(upper.path, "/foo");
    }

    #[test]
    fn redirects_resolve_only_to_https_targets() {
        let current = parse_https_url("https://github.com/a/b.exe").unwrap();
        assert_eq!(
            resolve_redirect(&current, "https://objects.githubusercontent.com/xyz").unwrap(),
            "https://objects.githubusercontent.com/xyz"
        );
        assert_eq!(
            resolve_redirect(&current, "/next/path").unwrap(),
            "https://github.com/next/path"
        );
        assert_eq!(
            resolve_redirect(&current, "//release-assets.githubusercontent.com/y").unwrap(),
            "https://release-assets.githubusercontent.com/y"
        );
        assert!(resolve_redirect(&current, "http://evil.example/x").is_err());
        assert!(resolve_redirect(&current, "relative/path").is_err());
        assert!(resolve_redirect(&current, "").is_err());
    }

    fn sample_release_json(tag: &str, version: &str, asset_name: &str, digest: Option<&str>) -> Value {
        let url = format!(
            "https://github.com/argenalmaz00/WallpaperAI/releases/download/{tag}/{asset_name}"
        );
        json!({
            "tag_name": tag,
            "name": format!("Wallpaper AI {version}"),
            "body": "## Changes\n- Update support",
            "published_at": "2027-01-01T10:00:00Z",
            "html_url": format!("https://github.com/argenalmaz00/WallpaperAI/releases/tag/{tag}"),
            "draft": false,
            "prerelease": false,
            "assets": [{
                "name": asset_name,
                "size": 12_345_678u64,
                "browser_download_url": url,
                "digest": digest,
            }],
        })
    }

    #[test]
    fn parses_release_and_prefers_setup_asset() {
        let release = parse_release(&sample_release_json(
            "v2.10.0",
            "2.10.0",
            "WallpaperAI-Setup.exe",
            Some("sha256:ABCDEF0123456789abcdef0123456789ABCDEF0123456789abcdef0123456789"),
        ))
        .unwrap();
        assert_eq!(release.version, "2.10.0");
        assert_eq!(release.tag, "v2.10.0");
        assert_eq!(release.title, "Wallpaper AI 2.10.0");
        assert!(release.notes.contains("Update support"));
        let asset = release.asset.unwrap();
        assert_eq!(asset.name, "WallpaperAI-Setup.exe");
        assert_eq!(asset.size, 12_345_678);
        assert_eq!(
            asset.sha256.as_deref(),
            Some("abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789")
        );
    }

    #[test]
    fn asset_selection_prefers_exact_setup_then_setup_like() {
        let mk = |name: &str, host: &str| -> Value {
            json!({
                "name": name,
                "size": 100u64,
                "browser_download_url": format!("https://{host}/download/{name}"),
            })
        };
        let assets = vec![
            mk("notes.txt", "github.com"),
            mk("WallpaperAI-Installer.exe", "github.com"),
            mk("WallpaperAI-Setup.exe", "github.com"),
        ];
        let picked = select_installer_asset(&assets).unwrap();
        assert_eq!(picked.name, "WallpaperAI-Setup.exe");

        // Case-insensitive match, and fallback to a setup/installer *.exe.
        let assets = vec![mk("wallpaperai-installer.exe", "github.com")];
        assert_eq!(
            select_installer_asset(&assets).unwrap().name,
            "wallpaperai-installer.exe"
        );

        // Non-setup executables and non-allowlisted hosts are not installable.
        let assets = vec![mk("WallpaperAI.exe", "github.com")];
        assert!(select_installer_asset(&assets).is_none());
        let assets = vec![mk("WallpaperAI-Setup.exe", "evil.example")];
        assert!(select_installer_asset(&assets).is_none());
        let assets = vec![mk("../WallpaperAI-Setup.exe", "github.com")];
        assert!(select_installer_asset(&assets).is_none());
        // Oversized / malformed digest entries.
        let assets = vec![json!({
            "name": "WallpaperAI-Setup.exe",
            "size": MAX_ASSET_BYTES + 1,
            "browser_download_url": "https://github.com/x/WallpaperAI-Setup.exe",
        })];
        assert!(select_installer_asset(&assets).is_none());
        let assets = vec![json!({
            "name": "WallpaperAI-Setup.exe",
            "size": 10u64,
            "browser_download_url": "https://github.com/x/WallpaperAI-Setup.exe",
            "digest": "sha512:abcd",
        })];
        let picked = select_installer_asset(&assets).unwrap();
        assert!(picked.sha256.is_none());
    }

    #[test]
    fn parse_latest_release_skips_drafts_and_prereleases() {
        let list = json!([
            sample_release_json("v3.0.0-rc1", "3.0.0-rc1", "WallpaperAI-Setup.exe", None),
            {"tag_name": "v9.9.9", "draft": true, "prerelease": false, "assets": []},
            sample_release_json("v2.11.0", "2.11.0", "WallpaperAI-Setup.exe", None),
            sample_release_json("v2.10.0", "2.10.0", "WallpaperAI-Setup.exe", None),
        ]);
        // Mark the first entry as a pre-release.
        let mut list = list;
        list[0]["prerelease"] = json!(true);
        let parsed = parse_latest_release(&list.to_string()).unwrap().unwrap();
        assert_eq!(parsed.version, "2.11.0");
        assert_eq!(parsed.tag, "v2.11.0");
    }

    #[test]
    fn parse_latest_release_empty_and_errors() {
        assert_eq!(parse_latest_release("[]").unwrap(), None);
        assert!(parse_latest_release("not json").is_err());
        assert!(parse_latest_release("{\"message\":\"Not Found\"}").is_err());
        // Release without a numeric tag is ignored -> no release.
        let list = json!([{"tag_name": "nightly", "assets": []}]);
        assert_eq!(parse_latest_release(&list.to_string()).unwrap(), None);
        // Release without any installer asset is still reported (no asset).
        let list = json!([sample_release_json("v2.12.0", "2.12.0", "notes.txt", None)]);
        let parsed = parse_latest_release(&list.to_string()).unwrap().unwrap();
        assert_eq!(parsed.version, "2.12.0");
        assert!(parsed.asset.is_none());
    }

    fn fake_downloaded(dir: &Path, version: &str) -> (DownloadedUpdate, ReleaseInfo) {
        let release = ReleaseInfo {
            tag: format!("v{version}"),
            version: version.to_string(),
            title: format!("Wallpaper AI {version}"),
            notes: "notes".into(),
            published_at: "2027-01-01T10:00:00Z".into(),
            html_url: String::new(),
            asset: Some(ReleaseAsset {
                name: "WallpaperAI-Setup.exe".into(),
                size: 0,
                url: "https://github.com/argenalmaz00/WallpaperAI/releases/download/x/WallpaperAI-Setup.exe".into(),
                sha256: None,
            }),
        };
        let bytes = b"MZfake-installer-payload";
        let path = dir.join("WallpaperAI-Setup.exe");
        fs::write(&path, bytes).unwrap();
        let downloaded = DownloadedUpdate {
            version: version.to_string(),
            tag: format!("v{version}"),
            file_name: "WallpaperAI-Setup.exe".into(),
            size: bytes.len() as u64,
            sha256: sha256_hex(bytes),
        };
        (downloaded, release)
    }

    fn view_of(manager: &UpdateManager) -> Value {
        manager.snapshot()
    }

    #[test]
    fn check_state_transitions_and_persistence() {
        let temp = TempDir::new("check");
        let manager = UpdateManager::with_dir(temp.0.clone());
        assert_eq!(view_of(&manager)["checkStatus"], "never");
        assert_eq!(view_of(&manager)["phase"], "idle");
        assert_eq!(view_of(&manager)["currentVersion"], VERSION);

        // Newer release -> available.
        let release = parse_release(&sample_release_json(
            "v99.0.0",
            "99.0.0",
            "WallpaperAI-Setup.exe",
            None,
        ))
        .unwrap();
        manager.finish_check(Ok(Some(release.clone())));
        let view = view_of(&manager);
        assert_eq!(view["checkStatus"], "available");
        assert_eq!(view["updateAvailable"], true);
        assert_eq!(view["release"]["version"], "99.0.0");
        assert_eq!(view["release"]["hasAsset"], true);
        assert_eq!(view["release"]["hasChecksum"], false);
        assert_eq!(view["release"]["assetName"], "WallpaperAI-Setup.exe");

        // Reloading from disk keeps the cached release info.
        let reloaded = UpdateManager::with_dir(temp.0.clone());
        let view = view_of(&reloaded);
        assert_eq!(view["checkStatus"], "available");
        assert_eq!(view["release"]["version"], "99.0.0");

        // No releases published yet.
        reloaded.finish_check(Ok(None));
        let view = view_of(&reloaded);
        assert_eq!(view["checkStatus"], "no_release");
        assert_eq!(view["updateAvailable"], false);
        assert!(view["release"].is_null());

        // Older/equal release -> up to date.
        let old = parse_release(&sample_release_json("v0.0.1", "0.0.1", "WallpaperAI-Setup.exe", None)).unwrap();
        reloaded.finish_check(Ok(Some(old)));
        let view = view_of(&reloaded);
        assert_eq!(view["checkStatus"], "up_to_date");
        assert_eq!(view["updateAvailable"], false);

        // Network failure keeps a readable error code.
        reloaded.finish_check(Err(FetchError::Http(404)));
        let view = view_of(&reloaded);
        assert_eq!(view["checkStatus"], "error");
        assert_eq!(view["checkError"], "not_found");
        reloaded.finish_check(Err(FetchError::Http(403)));
        assert_eq!(view_of(&reloaded)["checkError"], "rate_limited");
        reloaded.finish_check(Err(FetchError::Network("offline".into())));
        assert_eq!(view_of(&reloaded)["checkError"], "network");

        // A later successful check clears the error.
        reloaded.finish_check(Ok(None));
        let view = view_of(&reloaded);
        assert_eq!(view["checkStatus"], "no_release");
        assert_eq!(view["checkError"], "");
    }

    #[test]
    fn downloaded_update_is_restored_validated_and_discarded() {
        let temp = TempDir::new("downloaded");
        let (downloaded, release) = fake_downloaded(&temp.0, "99.0.0");
        persist_parts(
            &temp.0,
            &PersistedUpdateState {
                release: Some(release),
                downloaded: Some(downloaded.clone()),
            },
        );
        let manager = UpdateManager::with_dir(temp.0.clone());
        let view = view_of(&manager);
        assert_eq!(view["phase"], "downloaded");
        assert_eq!(view["downloaded"], true);
        assert_eq!(view["downloadedVersion"], "99.0.0");
        assert_eq!(view["downloadedFile"], "WallpaperAI-Setup.exe");
        assert_eq!(view["downloadedBytes"], downloaded.size);
        assert_eq!(view["totalBytes"], downloaded.size);
        assert_eq!(view["updateAvailable"], true);

        // Verification passes for the intact file and detects tampering.
        let path = installer_path(&temp.0, "WallpaperAI-Setup.exe").unwrap();
        assert!(verify_downloaded_file(&path, &downloaded).is_ok());
        fs::write(&path, b"MZfake-installer-payloaX").unwrap();
        assert_eq!(
            verify_downloaded_file(&path, &downloaded),
            Err("checksum".into())
        );
        fs::write(&path, b"not-a-pe-file-at-all").unwrap();
        let resized = DownloadedUpdate {
            size: 20,
            ..downloaded.clone()
        };
        assert_eq!(
            verify_downloaded_file(&path, &resized),
            Err("not_installer".into())
        );

        // Discard removes the file and clears downloaded state, keeps release.
        let dismissed = manager.discard();
        assert_eq!(dismissed["downloaded"], false);
        assert_eq!(dismissed["phase"], "idle");
        assert_eq!(dismissed["release"]["version"], "99.0.0");
        assert!(!temp.0.join("WallpaperAI-Setup.exe").exists());
        let persisted = load_persisted(&temp.0);
        assert!(persisted.downloaded.is_none());
        assert_eq!(persisted.release.unwrap().version, "99.0.0");
    }

    #[test]
    fn stale_or_missing_downloaded_update_is_cleaned_on_load() {
        // Missing file -> downloaded state dropped.
        let temp = TempDir::new("missing");
        let (downloaded, release) = fake_downloaded(&temp.0, "99.0.0");
        fs::remove_file(temp.0.join("WallpaperAI-Setup.exe")).unwrap();
        persist_parts(
            &temp.0,
            &PersistedUpdateState {
                release: Some(release),
                downloaded: Some(downloaded),
            },
        );
        let manager = UpdateManager::with_dir(temp.0.clone());
        assert_eq!(view_of(&manager)["downloaded"], false);
        assert_eq!(view_of(&manager)["phase"], "idle");

        // Version equal to the running build -> stale installer removed.
        let temp = TempDir::new("stale");
        let (downloaded, release) = fake_downloaded(&temp.0, VERSION);
        persist_parts(
            &temp.0,
            &PersistedUpdateState {
                release: Some(release),
                downloaded: Some(downloaded),
            },
        );
        let manager = UpdateManager::with_dir(temp.0.clone());
        let view = view_of(&manager);
        assert_eq!(view["downloaded"], false);
        assert!(!temp.0.join("WallpaperAI-Setup.exe").exists());
    }

    #[test]
    fn new_release_check_drops_downloaded_installer_of_another_version() {
        let temp = TempDir::new("switch");
        let (downloaded, release) = fake_downloaded(&temp.0, "99.0.0");
        persist_parts(
            &temp.0,
            &PersistedUpdateState {
                release: Some(release),
                downloaded: Some(downloaded),
            },
        );
        let manager = UpdateManager::with_dir(temp.0.clone());
        assert_eq!(view_of(&manager)["downloaded"], true);

        let newer = parse_release(&sample_release_json(
            "v100.0.0",
            "100.0.0",
            "WallpaperAI-Setup.exe",
            None,
        ))
        .unwrap();
        manager.finish_check(Ok(Some(newer)));
        let view = view_of(&manager);
        assert_eq!(view["downloaded"], false);
        assert_eq!(view["release"]["version"], "100.0.0");
        assert!(!temp.0.join("WallpaperAI-Setup.exe").exists());

        // A release with the same version keeps the downloaded installer.
        let (downloaded2, _) = fake_downloaded(&temp.0, "99.0.0");
        let release2 = parse_release(&sample_release_json(
            "v99.0.0",
            "99.0.0",
            "WallpaperAI-Setup.exe",
            None,
        ))
        .unwrap();
        persist_parts(
            &temp.0,
            &PersistedUpdateState {
                release: Some(release2.clone()),
                downloaded: Some(downloaded2),
            },
        );
        let manager = UpdateManager::with_dir(temp.0.clone());
        manager.finish_check(Ok(Some(release2)));
        assert_eq!(view_of(&manager)["downloaded"], true);
    }

    #[test]
    fn download_guard_errors_without_a_valid_release() {
        let temp = TempDir::new("download-guard");
        let manager = UpdateManager::with_dir(temp.0.clone());

        // No release yet.
        let view = manager.start_download();
        assert_eq!(view["downloadError"], "no_update");
        assert_eq!(view["phase"], "idle");

        // Release without an installer asset.
        let release = parse_release(&sample_release_json(
            "v99.0.0",
            "99.0.0",
            "notes.txt",
            None,
        ))
        .unwrap();
        assert!(release.asset.is_none());
        manager.finish_check(Ok(Some(release)));
        let view = manager.start_download();
        assert_eq!(view["downloadError"], "no_asset");
        assert_eq!(view["phase"], "idle");

        // Up-to-date release cannot be downloaded.
        let old = parse_release(&sample_release_json("v0.0.1", "0.0.1", "WallpaperAI-Setup.exe", None)).unwrap();
        manager.finish_check(Ok(Some(old)));
        let view = manager.start_download();
        assert_eq!(view["downloadError"], "no_update");

        // Downloading again while already downloaded is a no-op.
        let temp2 = TempDir::new("download-guard-2");
        let (downloaded, release) = fake_downloaded(&temp2.0, "99.0.0");
        persist_parts(
            &temp2.0,
            &PersistedUpdateState {
                release: Some(release),
                downloaded: Some(downloaded),
            },
        );
        let manager2 = UpdateManager::with_dir(temp2.0.clone());
        let view = manager2.start_download();
        assert_eq!(view["downloadError"], "");
        assert_eq!(view["phase"], "downloaded");
    }

    #[test]
    fn cancel_and_failed_download_reset_state() {
        let temp = TempDir::new("cancel");
        let manager = UpdateManager::with_dir(temp.0.clone());
        let flag = Arc::new(AtomicBool::new(false));
        {
            let mut inner = manager.inner.lock().unwrap();
            inner.downloading = true;
            inner.cancelling = false;
            inner.downloaded_bytes = 50;
            inner.total_bytes = 100;
            inner.cancel_flag = Some(flag.clone());
        }
        let view = manager.cancel_download();
        assert!(flag.load(AtomicOrdering::SeqCst));
        assert_eq!(view["cancelling"], true);
        assert_eq!(view["phase"], "downloading");
        assert_eq!(view["downloadedBytes"], 50);
        assert_eq!(view["totalBytes"], 100);

        manager.finish_download(Err(FetchError::Cancelled));
        let view = view_of(&manager);
        assert_eq!(view["phase"], "idle");
        assert_eq!(view["downloaded"], false);
        assert_eq!(view["cancelling"], false);
        assert_eq!(view["downloadError"], "");
        assert_eq!(view["downloadedBytes"], 0);

        {
            let mut inner = manager.inner.lock().unwrap();
            inner.downloading = true;
            inner.total_bytes = 100;
        }
        manager.finish_download(Err(FetchError::Checksum));
        let view = view_of(&manager);
        assert_eq!(view["phase"], "idle");
        assert_eq!(view["downloadError"], "checksum");
        assert_eq!(view["totalBytes"], 0);

        // Discarding while a download is running is refused.
        {
            let mut inner = manager.inner.lock().unwrap();
            inner.downloading = true;
        }
        let view = manager.discard();
        assert_eq!(view["downloadError"], "busy");
        assert_eq!(view["phase"], "downloading");
    }

    #[test]
    fn download_rejects_non_allowlisted_host_and_leaves_no_partial_file() {
        let temp = TempDir::new("host");
        let release = parse_release(&sample_release_json(
            "v99.0.0",
            "99.0.0",
            "WallpaperAI-Setup.exe",
            None,
        ))
        .unwrap();
        let asset = ReleaseAsset {
            name: "WallpaperAI-Setup.exe".into(),
            size: 10,
            url: "https://evil.example/WallpaperAI-Setup.exe".into(),
            sha256: None,
        };
        let cancel = AtomicBool::new(false);
        let result = download_installer(&temp.0, &release, &asset, &cancel, &|_, _| {});
        assert!(matches!(result, Err(FetchError::InvalidUrl(_))));
        assert!(!temp.0.join("WallpaperAI-Setup.exe").exists());
        assert!(!temp.0.join("WallpaperAI-Setup.exe.part").exists());

        // Also refuses plain http even on an allowlisted-looking host.
        let asset = ReleaseAsset {
            url: "http://github.com/a/WallpaperAI-Setup.exe".into(),
            ..asset
        };
        let result = download_installer(&temp.0, &release, &asset, &cancel, &|_, _| {});
        assert!(matches!(result, Err(FetchError::InvalidUrl(_))));
    }

    #[test]
    fn installer_args_show_progress_for_updates_and_welcome_wizard_otherwise() {
        let update = installer_args_for(true);
        assert!(update.contains("/SILENT"));
        assert!(!update.contains("/VERYSILENT"));
        assert!(update.contains("/SP-"));
        assert!(update.contains("/NOCANCEL"));
        assert!(update.contains("/NORESTART"));
        assert!(update.contains("/WAIUPDATE=1"));
        assert!(!update.contains("/SUPPRESSMSGBOXES"));
        assert_eq!(installer_args_for(false), "");
    }
}
