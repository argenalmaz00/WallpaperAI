//! Inference integration for Wallpaper AI.
//!
//! * [`ffi`] resolves the C ABI of a `stable-diffusion.dll` build at runtime.
//! * [`engine`] wraps one loaded engine/context and runs generations.
//! * [`worker`] implements the JSON-lines worker process protocol.
//!
//! The crate is used by the `WallpaperAIInferenceWorker` binary, which the
//! background service starts as a child process. The GUI never loads the
//! engine directly.

pub mod engine;
pub mod ffi;
pub mod worker;

pub use engine::{Engine, GeneratedImage};
pub use ffi::{engine_dir, list_devices, SdApi};

use std::path::Path;
use wallpaper_core::DeviceInfo;

/// Enumerate the compute devices of one engine build without loading a model.
pub fn probe_devices(dir: &Path, backend: &str) -> Result<Vec<DeviceInfo>, String> {
    let dll = dir.join("stable-diffusion.dll");
    if !dll.is_file() {
        return Err(format!(
            "The {backend} engine is not installed ({} is missing)",
            dll.display()
        ));
    }
    let api = SdApi::load(&dll)?;
    let mut out = Vec::new();
    for (name, upstream_desc, free, total) in list_devices(&api) {
        let lower = name.to_ascii_lowercase();
        let kind = if lower.starts_with("cpu") {
            "cpu"
        } else if lower.starts_with("cuda") {
            "cuda"
        } else if lower.starts_with("vulkan") {
            "vulkan"
        } else {
            backend
        };
        let mut description = if upstream_desc.is_empty() {
            name.clone()
        } else {
            format!("{name} — {upstream_desc}")
        };
        if total > 0 {
            description.push_str(&format!(
                " ({:.1} GiB free of {:.1} GiB)",
                free as f64 / 1_073_741_824.0,
                total as f64 / 1_073_741_824.0
            ));
        }
        out.push(DeviceInfo {
            id: lower,
            name: name.clone(),
            description,
            backend: kind.to_string(),
            free_bytes: free,
            total_bytes: total,
            available: true,
            unavailable_reason: String::new(),
        });
    }
    Ok(out)
}

/// Version string of the engine build in `dir`, or an error when missing.
pub fn engine_version(dir: &Path) -> Result<String, String> {
    let api = SdApi::load(&dir.join("stable-diffusion.dll"))?;
    // SAFETY: sd_version returns a static NUL terminated string.
    unsafe {
        let p = (api.sd_version)();
        Ok(ffi::cstr_opt(p).unwrap_or_else(|| "unknown".into()))
    }
}
