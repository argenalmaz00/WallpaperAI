//! Shared domain types, configuration, paths and persistent storage for Wallpaper AI.
//!
//! This crate is used by the service, the inference worker, the user agent,
//! the GUI and the scheduler. It contains no inference code.

pub mod db;
pub mod paths;
pub mod settings;
pub mod sysinfo;
pub mod types;

pub use db::Db;
pub use paths::*;
pub use settings::{Settings, SettingsStore};
pub use types::*;

/// Version string shown in the GUI and written to logs.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Named pipe used for GUI / agent <-> service communication.
pub const PIPE_NAME: &str = r"\\.\pipe\WallpaperAI";
/// Named pipe used for internal diagnostics.
pub const LOG_PIPE_NAME: &str = r"\\.\pipe\WallpaperAI.Log";
/// Windows service name.
pub const SERVICE_NAME: &str = "WallpaperAIService";
/// Windows service display name.
pub const SERVICE_DISPLAY_NAME: &str = "Wallpaper AI Background Service";
/// Maximum IPC control message size (8 MiB). Image data is never sent over IPC.
pub const MAX_IPC_MESSAGE_SIZE: usize = 8 * 1024 * 1024;
