//! Raw C ABI bindings to `stable-diffusion.dll` (stable-diffusion.cpp).
//!
//! The DLL is loaded at runtime from an engine directory so the same worker
//! binary can drive the CPU, CUDA or Vulkan build. Function pointers are
//! resolved once; a missing symbol produces a descriptive error instead of a
//! crash.

use std::ffi::{c_char, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const SD_STATUS_OK: i32 = 0;
pub const SD_STATUS_UNSUPPORTED: i32 = 5;
pub const SD_STATUS_OUT_OF_MEMORY: i32 = 6;
pub const SD_STATUS_LOAD_FAILED: i32 = 7;
pub const SD_STATUS_GENERATION_FAILED: i32 = 8;
pub const SD_STATUS_BUSY: i32 = 9;
pub const SD_STATUS_CANCELLED: i32 = 10;

pub const SD_CANCEL_ALL: i32 = 0;
pub const SD_CANCEL_RESET: i32 = 2;

pub const SD_TENSOR_U8: i32 = 1;

#[repr(C)]
pub struct SdProgress {
    pub stage: *const c_char,
    pub detail: *const c_char,
    pub unit: *const c_char,
    pub completed: i64,
    pub total: i64,
    pub stage_data: *const c_void,
}

#[repr(C)]
pub struct SdPreviewOptions {
    pub mode: *const c_char,
    pub interval: i32,
    pub denoised: bool,
    pub noisy: bool,
}

#[repr(C)]
pub struct SdProgressOptions {
    pub console_progress: bool,
    pub preview: SdPreviewOptions,
}

/// `sd_lora_t` from stable-diffusion.h: one LoRA adapter with its weight.
#[repr(C)]
pub struct SdLora {
    pub is_high_noise: bool,
    pub multiplier: f32,
    pub path: *const c_char,
}

pub type ProgressCb = unsafe extern "C" fn(*const SdProgress, *mut c_void);
pub type LogCb = unsafe extern "C" fn(i32, *const c_char, *mut c_void);

/// Load an engine DLL and resolve its dependencies from the engine directory
/// first. The CUDA engine ships `cudart64_12.dll`, `cublas64_12.dll` and
/// `cublasLt64_12.dll` next to `stable-diffusion.dll`; a plain `LoadLibrary`
/// (what `libloading::Library::new` does) only searches the application
/// directory, System32 and PATH for imports, so the installed application
/// would fail to load the CUDA engine unless the Toolkit happens to be on
/// PATH. `LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR` adds the DLL's own directory to
/// the dependency search path.
#[cfg(windows)]
fn load_engine_library(path: &Path) -> Result<libloading::Library, libloading::Error> {
    use libloading::os::windows::{
        Library as OsLibrary, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
    };
    // `LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR` requires an absolute DLL path; with a
    // relative path LoadLibraryExW fails without a useful error code.
    let full = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
    };
    // SAFETY: loading a DLL provided by the installation directory.
    let os_lib = unsafe {
        OsLibrary::load_with_flags(
            &full,
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
        )?
    };
    Ok(os_lib.into())
}

#[cfg(not(windows))]
fn load_engine_library(path: &Path) -> Result<libloading::Library, libloading::Error> {
    // SAFETY: loading a DLL provided by the installation directory.
    unsafe { libloading::Library::new(path) }
}

macro_rules! api {
    ($( $name:ident : $ty:ty ),* $(,)?) => {
        /// Resolved entry points of `stable-diffusion.dll`.
        pub struct SdApi {
            _lib: libloading::Library,
            $( pub $name: $ty, )*
        }

        impl SdApi {
            pub fn load(path: &Path) -> Result<Self, String> {
                let lib = load_engine_library(path)
                    .map_err(|e| format!("Failed to load {}: {e}", path.display()))?;
                unsafe {
                    $(
                        let $name: $ty =
                            match lib.get::<$ty>(concat!(stringify!($name), "\0").as_bytes()) {
                                Ok(s) => *s,
                                Err(e) => {
                                    return Err(format!(
                                        "{} does not export {}: {e}",
                                        path.display(),
                                        stringify!($name)
                                    ))
                                }
                            };
                    )*
                    Ok(SdApi { _lib: lib, $( $name, )* })
                }
            }
        }
    };
}

api! {
    sd_get_last_error: unsafe extern "C" fn() -> *const c_char,
    sd_version: unsafe extern "C" fn() -> *const c_char,
    sd_ctx_opt_create: unsafe extern "C" fn() -> *mut c_void,
    sd_img_gen_opt_create: unsafe extern "C" fn() -> *mut c_void,
    sd_opt_free: unsafe extern "C" fn(*mut c_void),
    sd_opt_set_string: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> i32,
    sd_opt_set_int: unsafe extern "C" fn(*mut c_void, *const c_char, i64) -> i32,
    sd_opt_set_float: unsafe extern "C" fn(*mut c_void, *const c_char, f64) -> i32,
    sd_opt_set_bool: unsafe extern "C" fn(*mut c_void, *const c_char, bool) -> i32,
    sd_opt_set_loras:
        unsafe extern "C" fn(*mut c_void, *const c_char, *const SdLora, usize) -> i32,
    sd_ctx_create: unsafe extern "C" fn(*const c_void, *mut *mut c_void) -> i32,
    sd_ctx_free: unsafe extern "C" fn(*mut c_void),
    sd_ctx_supports_image_generation: unsafe extern "C" fn(*const c_void) -> bool,
    sd_ctx_set_progress_callback:
        unsafe extern "C" fn(*mut c_void, Option<ProgressCb>, *mut c_void, *const SdProgressOptions) -> i32,
    sd_cancel_generation: unsafe extern "C" fn(*mut c_void, i32),
    sd_generate_image:
        unsafe extern "C" fn(*mut c_void, *const c_void, *mut *mut c_void) -> i32,
    sd_result_get_image_count: unsafe extern "C" fn(*const c_void) -> usize,
    sd_result_get_image: unsafe extern "C" fn(*const c_void, usize) -> *const c_void,
    sd_result_free: unsafe extern "C" fn(*mut c_void),
    sd_tensor_type: unsafe extern "C" fn(*const c_void) -> i32,
    sd_tensor_dim: unsafe extern "C" fn(*const c_void, usize) -> i64,
    sd_tensor_byte_size: unsafe extern "C" fn(*const c_void) -> usize,
    sd_tensor_data: unsafe extern "C" fn(*const c_void) -> *const c_void,
    sd_get_model_version_name: unsafe extern "C" fn(*const c_void) -> *const c_char,
    sd_list_devices: unsafe extern "C" fn(*mut c_char, usize) -> usize,
    sd_device_memory: unsafe extern "C" fn(*const c_char, *mut usize, *mut usize) -> bool,
    sd_set_log_callback: unsafe extern "C" fn(Option<LogCb>, *mut c_void, bool),
    sd_get_system_info: unsafe extern "C" fn() -> *const c_char,
}

pub fn cstr_opt(p: *const c_char) -> Option<String> {
    if p.is_null() {
        return None;
    }
    // SAFETY: the library guarantees NUL-terminated UTF-8 strings.
    Some(unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned())
}

pub fn last_error(api: &SdApi) -> String {
    // SAFETY: thread-local diagnostic owned by the library.
    unsafe { cstr_opt((api.sd_get_last_error)()) }.unwrap_or_else(|| "unknown error".to_string())
}

/// Status code to human readable text.
pub fn status_name(code: i32) -> &'static str {
    match code {
        0 => "ok",
        1 => "invalid argument",
        2 => "unknown option key",
        3 => "type mismatch",
        4 => "value out of range",
        5 => "unsupported",
        6 => "out of memory",
        7 => "model load failed",
        8 => "generation failed",
        9 => "busy",
        10 => "cancelled",
        _ => "unknown status",
    }
}

/// Helper around the option object so callers can chain `set_*` calls and get a
/// readable error mentioning the offending key.
pub struct Opt {
    pub ptr: *mut c_void,
    api: Arc<SdApi>,
}

impl Opt {
    pub fn new(api: Arc<SdApi>, ptr: *mut c_void, what: &'static str) -> Result<Self, String> {
        if ptr.is_null() {
            return Err(format!("Failed to allocate {what} options"));
        }
        Ok(Self { ptr, api })
    }

    fn key(k: &str) -> CString {
        CString::new(k).unwrap_or_else(|_| CString::new("x").unwrap())
    }

    pub fn str(&self, k: &str, v: &str) -> Result<&Self, String> {
        let key = Self::key(k);
        let val = CString::new(v).map_err(|_| format!("Value for {k} contains a NUL byte"))?;
        // SAFETY: valid option handle and NUL terminated strings.
        let st = unsafe { (self.api.sd_opt_set_string)(self.ptr, key.as_ptr(), val.as_ptr()) };
        if st == SD_STATUS_OK {
            Ok(self)
        } else {
            Err(format!("option '{k}': {} ({})", status_name(st), last_error(&self.api)))
        }
    }

    pub fn int(&self, k: &str, v: i64) -> Result<&Self, String> {
        let key = Self::key(k);
        // SAFETY: valid option handle.
        let st = unsafe { (self.api.sd_opt_set_int)(self.ptr, key.as_ptr(), v) };
        if st == SD_STATUS_OK {
            Ok(self)
        } else {
            Err(format!("option '{k}': {} ({})", status_name(st), last_error(&self.api)))
        }
    }

    pub fn float(&self, k: &str, v: f64) -> Result<&Self, String> {
        let key = Self::key(k);
        // SAFETY: valid option handle.
        let st = unsafe { (self.api.sd_opt_set_float)(self.ptr, key.as_ptr(), v) };
        if st == SD_STATUS_OK {
            Ok(self)
        } else {
            Err(format!("option '{k}': {} ({})", status_name(st), last_error(&self.api)))
        }
    }

    pub fn boolean(&self, k: &str, v: bool) -> Result<&Self, String> {
        let key = Self::key(k);
        // SAFETY: valid option handle.
        let st = unsafe { (self.api.sd_opt_set_bool)(self.ptr, key.as_ptr(), v) };
        if st == SD_STATUS_OK {
            Ok(self)
        } else {
            Err(format!("option '{k}': {} ({})", status_name(st), last_error(&self.api)))
        }
    }

    /// Set the per-image `loras` array: `(absolute_path, multiplier)` pairs.
    /// The C API copies the paths during the call, so the temporary CStrings
    /// only need to outlive the call itself.
    pub fn loras(&self, k: &str, items: &[(&str, f32)]) -> Result<&Self, String> {
        if items.is_empty() {
            return Ok(self);
        }
        let key = Self::key(k);
        let mut paths: Vec<CString> = Vec::with_capacity(items.len());
        for (p, w) in items {
            let p = p.trim();
            if p.is_empty() || !w.is_finite() {
                return Err(format!("option '{k}': LoRA requires a path and finite weight"));
            }
            paths.push(
                CString::new(p).map_err(|_| format!("LoRA path for option '{k}' contains a NUL byte"))?,
            );
        }
        let arr: Vec<SdLora> = items
            .iter()
            .zip(paths.iter())
            .map(|((_, w), p)| SdLora {
                is_high_noise: false,
                multiplier: *w,
                path: p.as_ptr(),
            })
            .collect();
        // SAFETY: valid option handle, array and NUL terminated paths live
        // for the duration of the call.
        let st = unsafe {
            (self.api.sd_opt_set_loras)(self.ptr, key.as_ptr(), arr.as_ptr(), arr.len())
        };
        if st == SD_STATUS_OK {
            Ok(self)
        } else {
            Err(format!("option '{k}': {} ({})", status_name(st), last_error(&self.api)))
        }
    }
}

impl Drop for Opt {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            // SAFETY: handle was allocated by sd_*_opt_create and is owned here.
            unsafe { (self.api.sd_opt_free)(self.ptr) };
            self.ptr = std::ptr::null_mut();
        }
    }
}

/// Devices enumerated by the currently loaded engine build.
/// Returns `(name, description, free_bytes, total_bytes)`.
pub fn list_devices(api: &SdApi) -> Vec<(String, String, u64, u64)> {
    let mut buf = vec![0u8; 64 * 1024];
    // SAFETY: buffer and length are valid; returns the required byte length.
    let n = unsafe { (api.sd_list_devices)(buf.as_mut_ptr() as *mut c_char, buf.len()) };
    if n == 0 || n >= buf.len() {
        return Vec::new();
    }
    // The engine returns `name\tdescription` lines without a trailing NUL in `n`.
    let text = String::from_utf8_lossy(&buf[..n]).into_owned();
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let (name, desc) = match line.split_once('\t') {
            Some((n, d)) => (n.trim(), d.trim()),
            None => (line, ""),
        };
        if name.is_empty() {
            continue;
        }
        let cname = CString::new(name).unwrap_or_default();
        let mut free = 0usize;
        let mut total = 0usize;
        // SAFETY: valid NUL terminated name.
        let ok = unsafe { (api.sd_device_memory)(cname.as_ptr(), &mut free, &mut total) };
        if ok {
            out.push((name.to_string(), desc.to_string(), free as u64, total as u64));
        } else {
            out.push((name.to_string(), desc.to_string(), 0, 0));
        }
    }
    out
}

/// Directory that contains `stable-diffusion.dll` for a backend key.
pub fn engine_dir(app_home: &Path, backend_key: &str) -> PathBuf {
    app_home.join("engines").join(backend_key)
}
