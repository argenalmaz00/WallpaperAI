//! Safe-ish wrapper around one loaded engine build.

use crate::ffi::*;
use image::imageops::FilterType;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use wallpaper_core::{GenerationParams, VaeDecodeMode};

static SEED_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Result of planning the desktop fit transform: a centred cover-crop of the
/// generated image followed by a resize to the requested output size. The
/// aspect ratio is always preserved (no stretching, no overflow).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FitPlan {
    pub crop_x: u32,
    pub crop_y: u32,
    pub crop_w: u32,
    pub crop_h: u32,
    pub out_w: u32,
    pub out_h: u32,
    /// True when the crop is enlarged with Lanczos3.
    pub upscaled: bool,
}

/// Plan the fit of `src_w x src_h` onto a `target_w x target_h` desktop.
///
/// * With `allow_upscale` the image is centre-cropped to the desktop aspect
///   ratio and Lanczos3-resized to exactly `target_w x target_h`.
/// * Without `allow_upscale` a generated image that is smaller than the
///   desktop is only centre-cropped to the desktop aspect ratio at native
///   resolution; Windows' "fill" wallpaper mode then scales the matching-aspect
///   result up to the screen without distortion. Larger images are still
///   downscaled to the exact target.
pub fn plan_fit(
    src_w: u32,
    src_h: u32,
    target_w: u32,
    target_h: u32,
    allow_upscale: bool,
) -> Option<FitPlan> {
    if src_w == 0 || src_h == 0 || target_w == 0 || target_h == 0 {
        return None;
    }
    let cover = (target_w as f64 / src_w as f64).max(target_h as f64 / src_h as f64);
    if cover > 1.0 && !allow_upscale {
        // Native-resolution crop with the desktop aspect ratio.
        let (cw, ch) = if src_w as f64 / src_h as f64 > target_w as f64 / target_h as f64 {
            // Source is wider than the target: keep full height.
            let cw = ((src_h as f64) * target_w as f64 / target_h as f64).round() as u32;
            (cw.clamp(1, src_w), src_h)
        } else {
            let ch = ((src_w as f64) * target_h as f64 / target_w as f64).round() as u32;
            (src_w, ch.clamp(1, src_h))
        };
        return Some(FitPlan {
            crop_x: (src_w - cw) / 2,
            crop_y: (src_h - ch) / 2,
            crop_w: cw,
            crop_h: ch,
            out_w: cw,
            out_h: ch,
            upscaled: false,
        });
    }
    let crop_w = ((target_w as f64 / cover).round() as u32).clamp(1, src_w);
    let crop_h = ((target_h as f64 / cover).round() as u32).clamp(1, src_h);
    Some(FitPlan {
        crop_x: (src_w - crop_w) / 2,
        crop_y: (src_h - crop_h) / 2,
        crop_w,
        crop_h,
        out_w: target_w,
        out_h: target_h,
        upscaled: cover > 1.0,
    })
}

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

    fn to_dynamic(&self) -> Result<image::DynamicImage, String> {
        if self.channels == 3 {
            Ok(
                image::RgbImage::from_raw(self.width, self.height, self.data.clone())
                    .ok_or_else(|| "image buffer size mismatch".to_string())?
                    .into(),
            )
        } else if self.channels == 1 {
            Ok(
                image::GrayImage::from_raw(self.width, self.height, self.data.clone())
                    .ok_or_else(|| "image buffer size mismatch".to_string())?
                    .into(),
            )
        } else {
            Err(format!("unsupported channel count {}", self.channels))
        }
    }

    /// Centre cover-crop + Lanczos3 resize to the desktop target (see
    /// [`plan_fit`]). Updates `width`, `height` and `data` (RGB, 3 channels)
    /// to the final image. Returns the applied plan.
    pub fn fit_to_desktop(
        &mut self,
        target_w: u32,
        target_h: u32,
        allow_upscale: bool,
    ) -> Result<FitPlan, String> {
        let plan = plan_fit(self.width, self.height, target_w, target_h, allow_upscale)
            .ok_or_else(|| "invalid fit target or source size".to_string())?;
        if plan.crop_w == self.width
            && plan.crop_h == self.height
            && plan.out_w == self.width
            && plan.out_h == self.height
        {
            return Ok(plan);
        }
        let img = self.to_dynamic()?;
        let cropped = img.crop_imm(plan.crop_x, plan.crop_y, plan.crop_w, plan.crop_h);
        let resized = if plan.out_w != plan.crop_w || plan.out_h != plan.crop_h {
            cropped.resize_exact(plan.out_w, plan.out_h, FilterType::Lanczos3)
        } else {
            cropped
        };
        let rgb = resized.to_rgb8();
        self.width = rgb.width();
        self.height = rgb.height();
        self.channels = 3;
        self.data = rgb.into_raw();
        Ok(plan)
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
    /// Quiet mode: caps the GPU-resident weight budget and always enables VAE
    /// tiling to lower peak memory during sampling and decode.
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
        // Always let the engine fit the model into the available VRAM (graph
        // splitting + weight offload to host RAM), both for quiet/background
        // and full/interactive jobs. GPU loads always receive an explicit
        // `max_vram` budget: a positive cap in quiet mode, otherwise a reserve
        // from live free VRAM so the rest of the card can be used. VAE tiling
        // is an image-generation option (applied in `generate`), not a context
        // option.
        opt.boolean("auto_fit", true)?;
        if let Some(spec) = max_vram_option(backend, vram_limit_mb) {
            opt.str("max_vram", &spec)?;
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

        let mut loras: Vec<(&str, f32)> = Vec::new();
        for l in &params.loras {
            let p = l.path.trim();
            if p.is_empty() {
                return Err(format!(
                    "LoRA {} has no resolved file path",
                    if l.lora_id.is_empty() {
                        "(unknown)"
                    } else {
                        &l.lora_id
                    }
                ));
            }
            if !Path::new(p).is_file() {
                return Err(format!("LoRA file not found: {p}"));
            }
            if !l.weight.is_finite() {
                return Err("LoRA weight must be a finite number".to_string());
            }
            loras.push((p, l.weight));
        }

        let opt = Opt::new(
            self.api.clone(),
            unsafe { (self.api.sd_img_gen_opt_create)() },
            "image",
        )?;
        opt.str("prompt", &params.prompt)?;
        if !params.negative_prompt.is_empty() {
            opt.str("negative_prompt", &params.negative_prompt)?;
        }
        if !loras.is_empty() {
            opt.loras("loras", &loras)?;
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
        if should_tile_vae(self.quiet, params.width, params.height, params.vae_decode) {
            // Tiled VAE decode keeps peak memory lower: always in quiet mode,
            // and up front for large outputs in Auto mode on every backend
            // (CPU included). At 1920x1080 the full-frame decode allocates a
            // large single buffer (~4.8 GB on GPU), fails, and the engine
            // retries with spatial tiling; asking for tiling directly avoids
            // the failed attempt and its slower retry, and bounds CPU decode
            // memory too. `Tiled` always requests it; `Full` only skips it for
            // non-quiet jobs (quiet mode keeps the safety tiling).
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
            return Err(format!(
                "Failed to register progress callback: {}",
                status_name(st)
            ));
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
                return Err(format!(
                    "Unexpected image tensor type {ttype} (expected U8)"
                ));
            }
            let rank = 3;
            let c = unsafe { (self.api.sd_tensor_dim)(tensor, 0) };
            let w = unsafe { (self.api.sd_tensor_dim)(tensor, 1) };
            let h = unsafe { (self.api.sd_tensor_dim)(tensor, 2) };
            if w <= 0 || h <= 0 || c <= 0 || c > 4 {
                return Err(format!(
                    "Unexpected image tensor shape [{c},{w},{h}] rank {rank}"
                ));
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
            let mut img = GeneratedImage {
                width: w as u32,
                height: h as u32,
                channels: c as u32,
                data: slice.to_vec(),
                seed,
                model_name: self.model_name.clone(),
                backend: self.backend.clone(),
                device: self.device.clone(),
            };
            if params.fit_to_desktop {
                if params.target_width == 0 || params.target_height == 0 {
                    return Err(
                        "Desktop fit was requested but the desktop target size is unknown".into(),
                    );
                }
                img.fit_to_desktop(
                    params.target_width,
                    params.target_height,
                    params.allow_upscale,
                )?;
            }
            Ok(img)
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

    /// Clear a pending cancellation request before a fresh generation starts.
    ///
    /// The native engine remembers a cancellation that arrives while it is idle
    /// until the next generation ends. The worker only calls this while the
    /// engine is idle and registered for a new job, so a cancel from the
    /// previous job (for example around model loading) cannot make this job
    /// fail once with a stale "cancelled" status.
    pub fn clear_cancel(&self) {
        if !self.ctx.is_null() {
            // SAFETY: sd_cancel_generation is designed for cross-thread use.
            unsafe { (self.api.sd_cancel_generation)(self.ctx, SD_CANCEL_RESET) };
        }
    }

    pub fn api(&self) -> &Arc<SdApi> {
        &self.api
    }

    /// Free/total bytes of the GPU device this engine runs on, queried through
    /// the already-loaded engine library (`sd_list_devices` /
    /// `sd_device_memory`), so idle monitoring needs no separate process or
    /// session probe. Returns `None` for the CPU backend or when the device
    /// memory cannot be determined.
    pub fn device_memory(&self) -> Option<(u64, u64)> {
        if self.backend.eq_ignore_ascii_case("cpu") {
            return None;
        }
        let devices = list_devices(&self.api);
        let wanted = self.device.trim();
        let backend_lower = self.backend.to_ascii_lowercase();
        // Prefer an exact device match; otherwise take the first device that
        // belongs to this engine's backend (never the CPU entry a GPU engine
        // also lists).
        let pick = if !wanted.is_empty() {
            devices
                .iter()
                .find(|(name, ..)| name.eq_ignore_ascii_case(wanted))
                .or_else(|| {
                    devices
                        .iter()
                        .find(|(name, ..)| name.to_ascii_lowercase().starts_with(&backend_lower))
                })
        } else {
            devices
                .iter()
                .find(|(name, ..)| name.to_ascii_lowercase().starts_with(&backend_lower))
        };
        pick.filter(|(_, _, _, total)| *total > 0)
            .map(|(_, _, free, total)| (*free, *total))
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

/// GPU `max_vram` option (GiB) for a context load.
///
/// The engine treats a positive value as a VRAM cap and a negative value as a
/// reserve subtracted from the live free VRAM; `auto_fit` offloads weights
/// beyond the resulting budget. GPU jobs always get an explicit budget: quiet
/// jobs cap at `vram_limit_mb`, full jobs reserve 512 MiB for the desktop,
/// driver and compositor and use the rest of free VRAM. CPU loads get none.
fn max_vram_option(backend: &str, vram_limit_mb: Option<u32>) -> Option<String> {
    if backend.eq_ignore_ascii_case("cpu") {
        return None;
    }
    match vram_limit_mb.filter(|mb| *mb > 0) {
        Some(mb) => {
            let gib = (mb as f64 / 1024.0).max(0.25);
            Some(format!("{gib:.3}"))
        }
        None => Some("-0.500".to_string()),
    }
}

/// Whether to ask the engine for spatial VAE tiling up front.
///
/// Quiet jobs always tile to keep peak memory low, regardless of the decode
/// mode. In `Auto` mode outputs above 1 megapixel (for example 1920x1080)
/// tile on every backend: a full-frame VAE decode on an 8 GB GPU card cannot
/// allocate its ~4.8 GB working buffer and the engine has to fall back to
/// tiling anyway, and on CPU tiling bounds the decode's host-memory spike.
/// Smaller full-mode jobs keep the plain decode path. `Tiled` always tiles;
/// `Full` uses the plain decode path for non-quiet jobs (quiet still tiles).
fn should_tile_vae(quiet: bool, width: u32, height: u32, mode: VaeDecodeMode) -> bool {
    let large = width as u64 * height as u64 > 1024 * 1024;
    match mode {
        VaeDecodeMode::Tiled => true,
        VaeDecodeMode::Full => quiet,
        VaeDecodeMode::Auto => quiet || large,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vae_tiling_enabled_for_quiet_and_large_outputs_on_every_backend() {
        // Auto (default): quiet jobs always tile.
        assert!(should_tile_vae(true, 512, 512, VaeDecodeMode::Auto));
        assert!(should_tile_vae(true, 1024, 1024, VaeDecodeMode::Auto));
        // Large outputs tile up front on GPU and CPU (1080p full-frame decode
        // fails to allocate on an 8 GB card and would retry with tiling
        // anyway; CPU decode would spike host memory similarly).
        assert!(should_tile_vae(false, 1920, 1080, VaeDecodeMode::Auto));
        assert!(should_tile_vae(false, 1024, 1025, VaeDecodeMode::Auto));
        assert!(should_tile_vae(false, 1080, 1920, VaeDecodeMode::Auto));
        // Small full-mode jobs use the plain decode path.
        assert!(!should_tile_vae(false, 1024, 1024, VaeDecodeMode::Auto));
        assert!(!should_tile_vae(false, 512, 512, VaeDecodeMode::Auto));

        // Tiled mode always tiles, even for small full-mode jobs.
        assert!(should_tile_vae(false, 512, 512, VaeDecodeMode::Tiled));
        assert!(should_tile_vae(false, 1024, 1024, VaeDecodeMode::Tiled));
        assert!(should_tile_vae(true, 512, 512, VaeDecodeMode::Tiled));

        // Full mode uses the plain decode path for non-quiet jobs, but quiet
        // mode keeps the memory-safety tiling.
        assert!(!should_tile_vae(false, 1920, 1080, VaeDecodeMode::Full));
        assert!(!should_tile_vae(false, 512, 512, VaeDecodeMode::Full));
        assert!(should_tile_vae(true, 512, 512, VaeDecodeMode::Full));
        assert!(should_tile_vae(true, 1920, 1080, VaeDecodeMode::Full));
    }

    #[test]
    fn max_vram_option_covers_all_gpu_modes_and_skips_cpu() {
        assert_eq!(max_vram_option("cpu", Some(3072)), None);
        assert_eq!(max_vram_option("cpu", None), None);
        // Quiet mode: positive cap in GiB (clamped to 0.25 GiB).
        assert_eq!(max_vram_option("vulkan", Some(3072)).as_deref(), Some("3.000"));
        assert_eq!(max_vram_option("cuda", Some(512)).as_deref(), Some("0.500"));
        assert_eq!(max_vram_option("vulkan", Some(100)).as_deref(), Some("0.250"));
        // Full mode (or a zero limit): reserve 512 MiB from live free VRAM.
        assert_eq!(max_vram_option("vulkan", None).as_deref(), Some("-0.500"));
        assert_eq!(max_vram_option("cuda", Some(0)).as_deref(), Some("-0.500"));
    }

    #[test]
    fn plan_fit_downscales_to_exact_target_aspect_preserving() {
        // 1024x1024 generated, 1920x1080 desktop: cover = 1.875, crop 1024x576.
        let p = plan_fit(1024, 1024, 1920, 1080, true).unwrap();
        assert_eq!(
            (p.crop_x, p.crop_y, p.crop_w, p.crop_h),
            (0, 224, 1024, 576)
        );
        assert_eq!((p.out_w, p.out_h), (1920, 1080));
        assert!(p.upscaled);
    }

    #[test]
    fn plan_fit_large_source_only_downscales() {
        // 2560x1440 generated onto a 1920x1080 desktop.
        let p = plan_fit(2560, 1440, 1920, 1080, false).unwrap();
        assert_eq!((p.crop_w, p.crop_h), (2560, 1440));
        assert_eq!((p.out_w, p.out_h), (1920, 1080));
        assert!(!p.upscaled);
        // 4:3 source onto a 16:9 target larger than the source: without
        // upscaling it is cropped to the desktop aspect at native resolution.
        let p = plan_fit(1024, 768, 1280, 720, false).unwrap();
        assert_eq!((p.crop_w, p.crop_h), (1024, 576));
        assert_eq!((p.crop_x, p.crop_y), (0, 96));
        assert_eq!((p.out_w, p.out_h), (1024, 576));
        assert!(!p.upscaled);
        // With upscaling allowed the same source becomes exactly 1280x720.
        let p = plan_fit(1024, 768, 1280, 720, true).unwrap();
        assert_eq!((p.crop_w, p.crop_h), (1024, 576));
        assert_eq!((p.out_w, p.out_h), (1280, 720));
        assert!(p.upscaled);
    }

    #[test]
    fn plan_fit_without_upscale_keeps_native_resolution_aspect_crop() {
        // 512x512 generated for 1920x1080 without upscaling: crop 512x288 at
        // native scale; output aspect equals the desktop aspect (16:9).
        let p = plan_fit(512, 512, 1920, 1080, false).unwrap();
        assert_eq!((p.crop_w, p.crop_h), (512, 288));
        assert_eq!((p.crop_x, p.crop_y), (0, 112));
        assert_eq!((p.out_w, p.out_h), (512, 288));
        assert!(!p.upscaled);
        // Wide source onto a taller target keeps full width and crops sides.
        let p = plan_fit(1600, 900, 1080, 1920, false).unwrap();
        assert_eq!((p.crop_w, p.crop_h), (506, 900));
        assert_eq!((p.out_w, p.out_h), (506, 900));
        assert!(!p.upscaled);
        assert!(plan_fit(0, 10, 10, 10, true).is_none());
    }

    #[test]
    fn generated_image_fit_reaches_exact_desktop_dimensions() {
        // Synthetic 64x32 red/blue image: left half red, right half blue.
        let (w, h) = (64u32, 32u32);
        let mut data = vec![0u8; (w * h * 3) as usize];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 3) as usize;
                if x < w / 2 {
                    data[i] = 255;
                } else {
                    data[i + 2] = 255;
                }
            }
        }
        let mut img = GeneratedImage {
            width: w,
            height: h,
            channels: 3,
            data,
            seed: 1,
            model_name: "test".into(),
            backend: "cpu".into(),
            device: String::new(),
        };
        // 16:9 target from a 2:1 source: centre crop (64x36 not possible -> 64x32
        // scaled: cover = max(32/64, 18/32) = 0.5625, crop 57x32).
        let plan = img.fit_to_desktop(32, 18, true).unwrap();
        assert_eq!((img.width, img.height), (32, 18));
        assert_eq!((plan.out_w, plan.out_h), (32, 18));
        assert_eq!(img.data.len(), 32 * 18 * 3);
        // Without upscaling a 64x32 source on a 1280x720 desktop stays 64x36-crop
        // (native aspect crop, no enlargement).
        let mut small = GeneratedImage {
            width: 64,
            height: 48,
            channels: 3,
            data: vec![128; 64 * 48 * 3],
            seed: 1,
            model_name: "test".into(),
            backend: "cpu".into(),
            device: String::new(),
        };
        let plan = small.fit_to_desktop(1280, 720, false).unwrap();
        assert_eq!((small.width, small.height), (64, 36));
        assert_eq!((plan.crop_w, plan.crop_h), (64, 36));
        assert!(!plan.upscaled);
    }
}
