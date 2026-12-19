//! Safe-ish wrapper around one loaded engine build.

use crate::ffi::*;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use wallpaper_core::GenerationParams;

static SEED_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A generated image in HWC interleaved RGB order.
pub struct GeneratedImage {
    pub width: u32,
    pub height: u32,
    pub channels: u32,
    pub data: Vec<u8>,
    pub seed: i64,
    pub model_name: String,
    pub backend: String,
    pub device: String,
}

impl GeneratedImage {
    /// Save as PNG. Uses the `image` crate; failures are returned verbatim.
    pub fn save_png(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let buf = if self.channels == 3 {
            image::RgbImage::from_raw(self.width, self.height, self.data.clone())
                .ok_or_else(|| "image buffer size mismatch".to_string())?
                .into()
        } else if self.channels == 1 {
            image::GrayImage::from_raw(self.width, self.height, self.data.clone())
                .ok_or_else(|| "image buffer size mismatch".to_string())?
                .into()
        } else {
            return Err(format!("unsupported channel count {}", self.channels));
        };
        let dyn_img: image::DynamicImage = buf;
        dyn_img
            .save_with_format(path, image::ImageFormat::Png)
            .map_err(|e| format!("Failed to write {}: {e}", path.display()))
    }
}

pub struct Engine {
    api: Arc<SdApi>,
    ctx: *mut c_void,
    model_path: PathBuf,
    pub model_name: String,
    pub backend: String,
    pub device: String,
    pub threads: u32,
    /// Quiet mode: enabled VAE tiling in the image-generation options to lower
    /// peak memory during decode.
    quiet: bool,
    pub engine_dir: PathBuf,
}

// The context is only used from the worker's generation thread; cancellation
// uses the thread-safe sd_cancel_generation entry point.
unsafe impl Send for Engine {}
unsafe impl Sync for Engine {}

struct ProgressBridge<'a> {
    cb: &'a mut dyn FnMut(&str, i64, i64),
}

unsafe extern "C" fn progress_trampoline(p: *const SdProgress, data: *mut c_void) {
    if p.is_null() || data.is_null() {
        return;
    }
    // SAFETY: data points to a live ProgressBridge for the duration of the call.
    let bridge = &mut *(data as *mut ProgressBridge<'_>);
    let progress = &*p;
    let stage = cstr_opt(progress.stage).unwrap_or_else(|| "sampling".to_string());
    let cb = &mut *bridge.cb;
    cb(&stage, progress.completed, progress.total);
}

impl Engine {
    /// Load `stable-diffusion.dll` from `engine_dir` and create a context for
    /// `model_path`. This performs the actual model load.
    pub fn load(
        engine_dir: &Path,
        backend: &str,
        model_path: &Path,
        threads: u32,
        quiet: bool,
        low_priority: bool,
        device: Option<&str>,
        vae_path: &str,
        vram_limit_mb: Option<u32>,
    ) -> Result<Self, String> {
        let dll = engine_dir.join("stable-diffusion.dll");
        if !dll.is_file() {
            return Err(format!(
                "Inference engine for backend '{backend}' is not installed ({} is missing)",
                dll.display()
            ));
        }
        let api = Arc::new(SdApi::load(&dll)?);

        // Never let a GPU-labelled job silently fall back to the CPU backend.
        // A session-0 service worker on a GPU-PV guest can enumerate only the
        // CPU device; report that honestly instead of generating on the CPU
        // while history claims the job used Vulkan/CUDA.
        if backend != "cpu" {
            let devices = crate::ffi::list_devices(&api);
            let names: Vec<String> = devices.iter().map(|(name, ..)| name.clone()).collect();
            let has_backend = devices.iter().any(|(name, ..)| {
                name.to_ascii_lowercase()
                    .starts_with(&backend.to_ascii_lowercase())
            });
            if !has_backend {
                return Err(format!(
                    "No {backend} device is available in this process session (the {backend} engine exposes: {}). GPU generation requires an interactive desktop session; sign in to Windows and retry, or select the CPU backend.",
                    if names.is_empty() {
                        "no devices".to_string()
                    } else {
                        names.join(", ")
                    }
                ));
            }
        }

        let threads = threads.max(1);
        let opt = Opt::new(api.clone(), unsafe { (api.sd_ctx_opt_create)() }, "context")?;
        let path_str = model_path.to_string_lossy().to_string();
        opt.str("model_path", &path_str)?;
        opt.int("n_threads", threads as i64)?;
        if let Some(dev) = device.map(str::trim).filter(|d| !d.is_empty()) {
            // Engine devices are addressed by their raw ggml names (CUDA0,
            // Vulkan0, CPU); the `backend` option selects the compute device.
            opt.str("backend", dev)?;
        }
        if !vae_path.trim().is_empty() {
            opt.str("vae_path", vae_path.trim())?;
        }
        if quiet {
            // Keep peak VRAM/RAM lower for background generation: let the
            // engine fit into free VRAM and optionally cap the GPU-resident
            // weight budget (the engine offloads the rest to RAM). VAE tiling
            // is an image-generation option (applied in `generate`), not a
            // context option.
            opt.boolean("auto_fit", true)?;
            if backend != "cpu" {
                if let Some(mb) = vram_limit_mb.filter(|v| *v > 0) {
                    let gib = (mb as f64 / 1024.0).max(0.25);
                    opt.str("max_vram", &format!("{gib:.3}"))?;
                }
            }
        }
        // `low_priority` is applied by the worker through the Windows process
        // priority class; nothing to set on the engine itself.
        let _ = low_priority;

        let mut ctx: *mut c_void = std::ptr::null_mut();
        // SAFETY: option object is valid and ctx_out points to writable memory.
        let status = unsafe { (api.sd_ctx_create)(opt.ptr, &mut ctx) };
        if status != SD_STATUS_OK || ctx.is_null() {
            return Err(format!(
                "Failed to load model {}: {} ({})",
                model_path.display(),
                status_name(status),
                last_error(&api)
            ));
        }
        // SAFETY: ctx is a valid context handle.
        if !unsafe { (api.sd_ctx_supports_image_generation)(ctx) } {
            // SAFETY: valid handle.
            unsafe { (api.sd_ctx_free)(ctx) };
            return Err(format!(
                "Model {} cannot generate images with this engine build",
                model_path.display()
            ));
        }
        // SAFETY: valid handle; NULL string.
        let model_name = unsafe { cstr_opt((api.sd_get_model_version_name)(ctx)) }
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "unknown".to_string());

        Ok(Self {
            api,
            ctx,
            model_path: model_path.to_path_buf(),
            model_name,
            backend: backend.to_string(),
            device: device.unwrap_or("").trim().to_string(),
            threads,
            quiet,
            engine_dir: engine_dir.to_path_buf(),
        })
    }

    pub fn model_path(&self) -> &Path {
        &self.model_path
    }

    /// Run a single image generation. `progress` receives (stage, completed, total).
    pub fn generate(
        &self,
        params: &GenerationParams,
        progress: &mut dyn FnMut(&str, i64, i64),
    ) -> Result<GeneratedImage, String> {
        // Deterministic seed: resolve -1 in Rust so the result can be reported.
        let seed = if params.seed < 0 {
            random_seed()
        } else {
            params.seed
        };

        let opt = Opt::new(self.api.clone(), unsafe { (self.api.sd_img_gen_opt_create)() }, "image")?;
        opt.str("prompt", &params.prompt)?;
        if !params.negative_prompt.is_empty() {
            opt.str("negative_prompt", &params.negative_prompt)?;
        }
        opt.int("width", params.width as i64)?;
        opt.int("height", params.height as i64)?;
        opt.int("seed", seed)?;
        opt.int("sample.steps", params.steps as i64)?;
        opt.float("sample.guidance.txt_cfg", params.cfg_scale as f64)?;
        if !params.sampler.is_empty() && params.sampler != "auto" {
            opt.str("sample.method", &params.sampler)?;
        }
        if !params.scheduler.is_empty() && params.scheduler != "auto" {
            opt.str("sample.scheduler", &params.scheduler)?;
        }
        opt.int("batch_count", 1)?;
        if self.quiet {
            // Tiled VAE decode keeps peak memory lower for background jobs.
            opt.boolean("vae_tiling.enabled", true)?;
        }

        // Progress callback for real sampling steps.
        let mut bridge = ProgressBridge { cb: progress };
        let popts = SdProgressOptions {
            console_progress: false,
            preview: SdPreviewOptions {
                mode: std::ptr::null(),
                interval: 0,
                denoised: false,
                noisy: false,
            },
        };
        // SAFETY: context is idle, bridge outlives generation.
        let st = unsafe {
            (self.api.sd_ctx_set_progress_callback)(
                self.ctx,
                Some(progress_trampoline),
                &mut bridge as *mut ProgressBridge<'_> as *mut c_void,
                &popts,
            )
        };
        if st != SD_STATUS_OK {
            return Err(format!("Failed to register progress callback: {}", status_name(st)));
        }

        let mut result: *mut c_void = std::ptr::null_mut();
        // SAFETY: valid context and option objects.
        let status = unsafe { (self.api.sd_generate_image)(self.ctx, opt.ptr, &mut result) };
        // Drop the callback registration before returning.
        unsafe {
            (self.api.sd_ctx_set_progress_callback)(
                self.ctx,
                None,
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        if status != SD_STATUS_OK || result.is_null() {
            return Err(format!(
                "Generation failed: {} ({})",
                status_name(status),
                last_error(&self.api)
            ));
        }

        let out = (|| -> Result<GeneratedImage, String> {
            // SAFETY: result handle is valid until sd_result_free.
            let count = unsafe { (self.api.sd_result_get_image_count)(result) };
            if count == 0 {
                return Err("Engine returned no images".to_string());
            }
            let tensor = unsafe { (self.api.sd_result_get_image)(result, 0) };
            if tensor.is_null() {
                return Err("Engine returned a null image tensor".to_string());
            }
            let ttype = unsafe { (self.api.sd_tensor_type)(tensor) };
            if ttype != SD_TENSOR_U8 {
                return Err(format!("Unexpected image tensor type {ttype} (expected U8)"));
            }
            let rank = 3;
            let c = unsafe { (self.api.sd_tensor_dim)(tensor, 0) };
            let w = unsafe { (self.api.sd_tensor_dim)(tensor, 1) };
            let h = unsafe { (self.api.sd_tensor_dim)(tensor, 2) };
            if w <= 0 || h <= 0 || c <= 0 || c > 4 {
                return Err(format!("Unexpected image tensor shape [{c},{w},{h}] rank {rank}"));
            }
            let bytes = unsafe { (self.api.sd_tensor_byte_size)(tensor) };
            let data_ptr = unsafe { (self.api.sd_tensor_data)(tensor) };
            if data_ptr.is_null() {
                return Err("Image tensor has no data".to_string());
            }
            let expected = (c * w * h) as usize;
            if bytes < expected {
                return Err(format!("Image tensor is too small: {bytes} < {expected}"));
            }
            // SAFETY: the tensor owns `bytes` readable bytes, validated above.
            let slice = unsafe { std::slice::from_raw_parts(data_ptr as *const u8, expected) };
            Ok(GeneratedImage {
                width: w as u32,
                height: h as u32,
                channels: c as u32,
                data: slice.to_vec(),
                seed,
                model_name: self.model_name.clone(),
                backend: self.backend.clone(),
                device: self.device.clone(),
            })
        })();

        // SAFETY: result was created by this API and is owned here.
        unsafe { (self.api.sd_result_free)(result) };
        out
    }

    /// Request cancellation of the running generation. Safe to call from any thread.
    pub fn cancel(&self) {
        if !self.ctx.is_null() {
            // SAFETY: sd_cancel_generation is designed for cross-thread use.
            unsafe { (self.api.sd_cancel_generation)(self.ctx, SD_CANCEL_ALL) };
        }
    }

    pub fn api(&self) -> &Arc<SdApi> {
        &self.api
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        if !self.ctx.is_null() {
            // SAFETY: context is owned by this Engine.
            unsafe { (self.api.sd_ctx_free)(self.ctx) };
            self.ctx = std::ptr::null_mut();
        }
    }
}

fn random_seed() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let c = SEED_COUNTER.fetch_add(1, Ordering::Relaxed);
    // Mix so two requests in the same nanosecond still differ; keep it positive
    // and within the range accepted by the engine (int32).
    let mixed = nanos ^ (c.wrapping_mul(0x9E3779B97F4A7C15));
    ((mixed >> 1) % 2_147_483_646) as i64 + 1
}
