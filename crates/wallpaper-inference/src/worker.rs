//! JSON-lines protocol between the background service and the inference worker.
//!
//! The service spawns `WallpaperAIInferenceWorker.exe` as a child process with
//! redirected stdin/stdout. One job is processed at a time; the main thread
//! reads control messages (Cancel/Ping/Shutdown) while generation runs on a
//! dedicated thread so cancellation and liveness checks stay responsive.

use crate::engine::Engine;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use wallpaper_core::GenerationParams;

/// Idle models are unloaded after this long without a generation or probe.
pub const IDLE_UNLOAD_AFTER: Duration = Duration::from_secs(60);
/// How often the worker-side memory monitor checks idle time and free VRAM.
const MEMORY_MONITOR_INTERVAL: Duration = Duration::from_secs(2);
/// Unload a cached GPU model when the device reports less free VRAM than this
/// while no generation is running. Below 768 MB free the model leaves too
/// little headroom for the desktop, browser and compositor (and a following
/// job would fail its own VRAM pre-flight), so the model memory is returned
/// immediately.
pub const LOW_VRAM_FREE_MB: u64 = 768;

#[cfg(windows)]
mod prio {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn SetPriorityClass(handle: *mut c_void, class: u32) -> i32;
        fn GetProcessAffinityMask(handle: *mut c_void, process_mask: *mut usize, system_mask: *mut usize) -> i32;
        fn SetProcessAffinityMask(handle: *mut c_void, mask: usize) -> i32;
    }
    pub const NORMAL_PRIORITY_CLASS: u32 = 0x20;
    pub const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x4000;
    pub fn set_priority(class: u32) {
        unsafe {
            SetPriorityClass(GetCurrentProcess(), class);
        }
    }
    /// Restrict the worker process to `mask` (bit i = logical CPU i). `0` means
    /// no restriction. Returns the previous process affinity so it can be
    /// restored when the job finishes.
    pub fn set_affinity(mask: u64) -> Option<usize> {
        unsafe {
            let mut proc_mask: usize = 0;
            let mut sys_mask: usize = 0;
            if GetProcessAffinityMask(GetCurrentProcess(), &mut proc_mask, &mut sys_mask) == 0 {
                return None;
            }
            if mask == 0 {
                return Some(proc_mask);
            }
            let wanted = (mask as usize) & sys_mask;
            if wanted == 0 || wanted == proc_mask {
                return Some(proc_mask);
            }
            if SetProcessAffinityMask(GetCurrentProcess(), wanted) != 0 {
                Some(proc_mask)
            } else {
                None
            }
        }
    }
    pub fn restore_affinity(prev: Option<usize>) {
        if let Some(mask) = prev {
            unsafe {
                SetProcessAffinityMask(GetCurrentProcess(), mask);
            }
        }
    }
}
#[cfg(not(windows))]
mod prio {
    pub const NORMAL_PRIORITY_CLASS: u32 = 0;
    pub const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0;
    pub fn set_priority(_class: u32) {}
    pub fn set_affinity(_mask: u64) -> Option<usize> {
        None
    }
    pub fn restore_affinity(_prev: Option<usize>) {}
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type")]
pub enum WorkerRequest {
    Generate {
        job_id: String,
        params: GenerationParams,
        model_path: String,
        engine_dir: String,
        #[serde(default)]
        threads: u32,
        #[serde(default)]
        quiet: bool,
        #[serde(default)]
        low_priority: bool,
        #[serde(default)]
        device: Option<String>,
        #[serde(default)]
        vae_path: Option<String>,
        /// Bitmask of logical CPUs the worker may run on (0 = all cores).
        #[serde(default)]
        affinity_mask: u64,
        /// Quiet-mode GPU memory cap in MB (None = no explicit cap).
        #[serde(default)]
        vram_limit_mb: Option<u32>,
        output_path: String,
    },
    Cancel {
        job_id: String,
    },
    ProbeModel {
        request_id: String,
        model_path: String,
        engine_dir: String,
        #[serde(default)]
        threads: u32,
        #[serde(default)]
        device: Option<String>,
        #[serde(default)]
        vae_path: Option<String>,
    },
    /// Drop the cached engine if no generation is running so its memory
    /// (VRAM/RAM) is returned to the OS. Acknowledged with
    /// `WorkerEvent::Unloaded`; when a generation is in progress the worker
    /// answers `ok: false` and keeps the engine loaded.
    Unload,
    Ping,
    Shutdown,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum WorkerEvent {
    Ready { version: String, pid: u32 },
    Loading { job_id: String, backend: String },
    Progress { job_id: String, stage: String, step: i64, total: i64 },
    Done {
        job_id: String,
        output_path: String,
        width: u32,
        height: u32,
        seed: i64,
        model_name: String,
        backend: String,
        duration_ms: u64,
    },
    Error { job_id: String, message: String, cancelled: bool },
    ProbeResult {
        request_id: String,
        ok: bool,
        model_name: String,
        supported: bool,
        message: String,
    },
    /// Answer to `WorkerRequest::Unload`, or an asynchronous notification from
    /// the idle/VRAM monitor that the cached model was dropped. `reason` is
    /// one of `requested`, `idle`, `low_vram` or `busy`.
    Unloaded {
        ok: bool,
        #[serde(default)]
        reason: String,
        #[serde(default)]
        message: String,
    },
    Pong,
    Bye,
}

impl WorkerEvent {
    pub fn to_line(&self) -> String {
        serde_json::to_string(self)
            .unwrap_or_else(|_| "{\"type\":\"Error\",\"message\":\"serialize\"}".into())
    }
}

/// Event sink used by the worker to report progress to the service.
pub type EventSink = Arc<dyn Fn(WorkerEvent) + Send + Sync>;

struct CachedEngine {
    key: (String, String, u32, bool, String, String, Option<u32>),
    engine: Arc<Engine>,
}

struct Running {
    job_id: String,
    cancelled: Arc<AtomicBool>,
    /// Set once the engine finished loading (and registered right when the
    /// Generate request is accepted as `None`, so the worker counts as busy
    /// during model loading too). Used for cross-thread cancellation.
    engine: Option<Arc<Engine>>,
}

pub struct Worker {
    sink: EventSink,
    cache: Mutex<Option<CachedEngine>>,
    running: Mutex<Option<Running>>,
    /// True while a `ProbeModel` runs on its own thread. Probes spend most of
    /// their time blocking in engine load/FFI, so they must never run on the
    /// stdin control loop (which has to keep answering Ping/Cancel). While set,
    /// the worker counts as busy for Generate/Probe/Unload and the memory
    /// monitor leaves it alone.
    probe_running: AtomicBool,
    /// Last time the cached model was loaded or a generation/probe finished.
    last_activity: Mutex<Instant>,
}

impl Worker {
    pub fn new(sink: EventSink) -> Self {
        Self {
            sink,
            cache: Mutex::new(None),
            running: Mutex::new(None),
            probe_running: AtomicBool::new(false),
            last_activity: Mutex::new(Instant::now()),
        }
    }

    fn emit(&self, ev: WorkerEvent) {
        (self.sink)(ev);
    }

    fn touch_activity(&self) {
        if let Ok(mut t) = self.last_activity.lock() {
            *t = Instant::now();
        }
    }

    /// True while a generation job is registered (including model loading).
    fn generating(&self) -> bool {
        self.running.lock().map(|g| g.is_some()).unwrap_or(false)
    }

    /// True while a generation or a model probe occupies the worker.
    pub fn busy(&self) -> bool {
        self.generating() || self.probe_running.load(Ordering::SeqCst)
    }

    /// Handle one request line. Returns false when the worker should exit.
    pub fn handle(self: &Arc<Self>, line: &str) -> bool {
        let req: WorkerRequest = match serde_json::from_str(line) {
            Ok(r) => r,
            Err(e) => {
                self.emit(WorkerEvent::Error {
                    job_id: String::new(),
                    message: format!("Invalid worker request: {e}"),
                    cancelled: false,
                });
                return true;
            }
        };
        match req {
            WorkerRequest::Ping => self.emit(WorkerEvent::Pong),
            WorkerRequest::Shutdown => {
                self.emit(WorkerEvent::Bye);
                return false;
            }
            WorkerRequest::Cancel { job_id } => {
                if let Ok(guard) = self.running.lock() {
                    if let Some(r) = guard.as_ref() {
                        if r.job_id == job_id || job_id.is_empty() {
                            r.cancelled.store(true, Ordering::SeqCst);
                            if let Some(engine) = r.engine.as_ref() {
                                engine.cancel();
                            }
                        }
                    }
                }
            }
            WorkerRequest::Unload => {
                if self.busy() {
                    self.emit(WorkerEvent::Unloaded {
                        ok: false,
                        reason: "busy".into(),
                        message: "Worker is busy generating an image; the model was not unloaded"
                            .into(),
                    });
                } else {
                    let removed = {
                        let taken = self.cache.lock().ok().and_then(|mut g| g.take());
                        let had = taken.is_some();
                        // Drop the last cached reference (and with it the engine
                        // context / sd_ctx_free) before acknowledging.
                        drop(taken);
                        had
                    };
                    if removed {
                        tracing::info!("Model unloaded from memory on request");
                    }
                    self.emit(WorkerEvent::Unloaded {
                        ok: true,
                        reason: "requested".into(),
                        message: if removed {
                            "Model unloaded from memory".into()
                        } else {
                            "No model was loaded".into()
                        },
                    });
                }
            }
            WorkerRequest::ProbeModel {
                request_id,
                model_path,
                engine_dir,
                threads,
                device,
                vae_path,
            } => {
                if self.busy() {
                    self.emit(WorkerEvent::ProbeResult {
                        request_id,
                        ok: false,
                        model_name: String::new(),
                        supported: false,
                        message: "Worker is busy generating an image".into(),
                    });
                    return true;
                }
                // Loading a model for a probe can block for minutes inside the
                // engine; run it on its own thread so the control loop stays
                // free to answer Ping/Cancel/Shutdown.
                self.probe_running.store(true, Ordering::SeqCst);
                let worker = self.clone();
                let spawn_request_id = request_id.clone();
                let spawned = std::thread::Builder::new()
                    .name("sd-probe".into())
                    .spawn(move || {
                        worker.run_probe(
                            request_id,
                            model_path,
                            engine_dir,
                            threads,
                            device,
                            vae_path,
                        );
                    });
                if let Err(e) = spawned {
                    self.probe_running.store(false, Ordering::SeqCst);
                    self.emit(WorkerEvent::ProbeResult {
                        request_id: spawn_request_id,
                        ok: false,
                        model_name: String::new(),
                        supported: false,
                        message: format!("Failed to start model probe thread: {e}"),
                    });
                }
            }
            WorkerRequest::Generate {
                job_id,
                params,
                model_path,
                engine_dir,
                threads,
                quiet,
                low_priority,
                device,
                vae_path,
                affinity_mask,
                vram_limit_mb,
                output_path,
            } => {
                if self.busy() {
                    self.emit(WorkerEvent::Error {
                        job_id,
                        message: "Worker is busy with another generation".into(),
                        cancelled: false,
                    });
                    return true;
                }
                if let Err(msg) = params.validate() {
                    self.emit(WorkerEvent::Error {
                        job_id,
                        message: msg,
                        cancelled: false,
                    });
                    return true;
                }
                // Register the running job before spawning the thread so the
                // worker already counts as busy while the model loads and a
                // Cancel/Unload that arrives during loading is handled safely.
                let cancelled = Arc::new(AtomicBool::new(false));
                match self.running.lock() {
                    Ok(mut run) => {
                        *run = Some(Running {
                            job_id: job_id.clone(),
                            cancelled: cancelled.clone(),
                            engine: None,
                        });
                    }
                    Err(_) => {
                        self.emit(WorkerEvent::Error {
                            job_id,
                            message: "Worker state lock is poisoned".into(),
                            cancelled: false,
                        });
                        return true;
                    }
                }
                let worker = self.clone();
                let spawn_job_id = job_id.clone();
                let spawned = std::thread::Builder::new()
                    .name("sd-generate".into())
                    .spawn(move || {
                        worker.run_generation(
                            job_id,
                            params,
                            model_path,
                            engine_dir,
                            threads,
                            quiet,
                            low_priority,
                            device,
                            vae_path,
                            affinity_mask,
                            vram_limit_mb,
                            output_path,
                            cancelled,
                        );
                    });
                if let Err(e) = spawned {
                    if let Ok(mut run) = self.running.lock() {
                        *run = None;
                    }
                    self.emit(WorkerEvent::Error {
                        job_id: spawn_job_id,
                        message: format!("Failed to start generation thread: {e}"),
                        cancelled: false,
                    });
                }
            }
        }
        true
    }

    /// Execute one model probe off the control thread. The `ProbeFlag` guard
    /// clears `probe_running` even if the engine panics, and stays set until
    /// the result event was emitted.
    fn run_probe(
        &self,
        request_id: String,
        model_path: String,
        engine_dir: String,
        threads: u32,
        device: Option<String>,
        vae_path: Option<String>,
    ) {
        struct ProbeFlag<'a>(&'a AtomicBool);
        impl Drop for ProbeFlag<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::SeqCst);
            }
        }
        let _flag = ProbeFlag(&self.probe_running);
        let started = Instant::now();
        let backend = backend_from_engine_dir(&engine_dir);
        let res = self.get_engine(
            &engine_dir,
            &model_path,
            threads.max(1),
            false,
            false,
            &backend,
            "",
            device.as_deref(),
            vae_path.as_deref().unwrap_or(""),
            None,
        );
        // Start the idle countdown when the probe completes.
        self.touch_activity();
        let ev = match res {
            Ok(e) => {
                tracing::info!(
                    "Model probe ok: {} ({}, {:.1}s)",
                    e.model_name,
                    e.backend,
                    started.elapsed().as_secs_f32()
                );
                WorkerEvent::ProbeResult {
                    request_id,
                    ok: true,
                    model_name: e.model_name.clone(),
                    supported: true,
                    message: format!(
                        "Loaded in {:.1}s using {} thread(s)",
                        started.elapsed().as_secs_f32(),
                        e.threads
                    ),
                }
            }
            Err(msg) => WorkerEvent::ProbeResult {
                request_id,
                ok: false,
                model_name: String::new(),
                supported: false,
                message: msg,
            },
        };
        self.emit(ev);
    }

    #[allow(clippy::too_many_arguments)]
    fn get_engine(
        &self,
        engine_dir: &str,
        model_path: &str,
        threads: u32,
        quiet: bool,
        low_priority: bool,
        backend: &str,
        job_id: &str,
        device: Option<&str>,
        vae_path: &str,
        vram_limit_mb: Option<u32>,
    ) -> Result<Arc<Engine>, String> {
        // Opening a job/probe resets the idle countdown immediately.
        self.touch_activity();
        let device = device.unwrap_or("").trim().to_string();
        let vae_path = vae_path.trim().to_string();
        // The CPU backend has no VRAM budget; GPU jobs keep the cap (quiet) or
        // no cap (full: the engine applies its reserve-based max_vram). The
        // value is part of the cache key so quiet and full budgets never share
        // an engine context.
        let vram_limit_mb = normalize_vram_limit(backend, vram_limit_mb);
        let key = (
            engine_dir.to_string(),
            model_path.to_string(),
            threads,
            quiet,
            device.clone(),
            vae_path.clone(),
            vram_limit_mb,
        );
        if let Ok(guard) = self.cache.lock() {
            if let Some(c) = guard.as_ref() {
                if c.key == key {
                    return Ok(c.engine.clone());
                }
            }
        }
        // Release the previous engine first so its memory is returned before
        // loading the next model.
        if let Ok(mut guard) = self.cache.lock() {
            *guard = None;
        }
        if !job_id.is_empty() {
            self.emit(WorkerEvent::Loading {
                job_id: job_id.to_string(),
                backend: backend.to_string(),
            });
        }
        let dir = PathBuf::from(engine_dir);
        let model = PathBuf::from(model_path);
        if !model.is_file() {
            return Err(format!("Model file not found: {}", model.display()));
        }
        let dev = if device.is_empty() {
            None
        } else {
            Some(device.as_str())
        };
        let eng = Engine::load(
            &dir,
            backend,
            &model,
            threads,
            quiet,
            low_priority,
            dev,
            &vae_path,
            vram_limit_mb,
        )?;
        let arc = Arc::new(eng);
        if let Ok(mut guard) = self.cache.lock() {
            *guard = Some(CachedEngine {
                key,
                engine: arc.clone(),
            });
        }
        // The idle countdown starts when loading finished, not when it began.
        self.touch_activity();
        Ok(arc)
    }

    #[allow(clippy::too_many_arguments)]
    fn run_generation(
        self: Arc<Self>,
        job_id: String,
        params: GenerationParams,
        model_path: String,
        engine_dir: String,
        threads: u32,
        quiet: bool,
        low_priority: bool,
        device: Option<String>,
        vae_path: Option<String>,
        affinity_mask: u64,
        vram_limit_mb: Option<u32>,
        output_path: String,
        cancelled: Arc<AtomicBool>,
    ) {
        let started = Instant::now();
        let backend = backend_from_engine_dir(&engine_dir);
        let threads = if threads == 0 { 4 } else { threads };

        if low_priority {
            prio::set_priority(prio::BELOW_NORMAL_PRIORITY_CLASS);
        }
        let prev_affinity = prio::set_affinity(affinity_mask);

        let result = self.generate_inner(
            &job_id,
            &params,
            &model_path,
            &engine_dir,
            threads,
            quiet,
            low_priority,
            &backend,
            &cancelled,
            device.as_deref(),
            vae_path.as_deref().unwrap_or(""),
            vram_limit_mb,
        );

        if let Ok(mut g) = self.running.lock() {
            *g = None;
        }
        // The job is finished: the idle countdown to the automatic unload
        // starts now.
        self.touch_activity();
        prio::restore_affinity(prev_affinity);
        if low_priority {
            prio::set_priority(prio::NORMAL_PRIORITY_CLASS);
        }

        match result {
            Ok((img, model_name)) => match img.save_png(std::path::Path::new(&output_path)) {
                Ok(()) => self.emit(WorkerEvent::Done {
                    job_id,
                    output_path,
                    width: img.width,
                    height: img.height,
                    seed: img.seed,
                    model_name,
                    backend: img.backend,
                    duration_ms: started.elapsed().as_millis() as u64,
                }),
                Err(message) => self.emit(WorkerEvent::Error {
                    job_id,
                    message,
                    cancelled: false,
                }),
            },
            Err(message) => {
                let was_cancelled = cancelled.load(Ordering::SeqCst)
                    || message.to_ascii_lowercase().contains("cancel");
                self.emit(WorkerEvent::Error {
                    job_id,
                    message,
                    cancelled: was_cancelled,
                });
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn generate_inner(
        &self,
        job_id: &str,
        params: &GenerationParams,
        model_path: &str,
        engine_dir: &str,
        threads: u32,
        quiet: bool,
        low_priority: bool,
        backend: &str,
        cancelled: &Arc<AtomicBool>,
        device: Option<&str>,
        vae_path: &str,
        vram_limit_mb: Option<u32>,
    ) -> Result<(crate::engine::GeneratedImage, String), String> {
        // A cancel that arrived before this thread even started the engine
        // load is honoured immediately instead of loading a model for nothing.
        if cancelled.load(Ordering::SeqCst) {
            return Err("Generation cancelled".into());
        }
        let engine = self.get_engine(
            engine_dir,
            model_path,
            threads,
            quiet,
            low_priority,
            backend,
            job_id,
            device,
            vae_path,
            vram_limit_mb,
        )?;

        // Register the loaded engine while holding the running lock. Cancel
        // handlers take the same lock, so clearing a stale pending cancel here
        // cannot race with a new cancel request for this job. A cancel that
        // arrived while loading is honoured without touching the idle engine.
        {
            let mut run = self.running.lock().map_err(|_| "lock poisoned".to_string())?;
            match run.as_mut() {
                Some(r) => {
                    if r.cancelled.load(Ordering::SeqCst) {
                        return Err("Generation cancelled".into());
                    }
                }
                None => {
                    // Defensive fallback: normally `handle(Generate)` already
                    // registered the Running entry before spawning this thread.
                    if cancelled.load(Ordering::SeqCst) {
                        return Err("Generation cancelled".into());
                    }
                    *run = Some(Running {
                        job_id: job_id.to_string(),
                        cancelled: cancelled.clone(),
                        engine: None,
                    });
                }
            }
            // The engine is idle here (no generation has started yet), but an
            // earlier job cancelled around load/registration may have left a
            // pending SD_CANCEL_ALL inside it. Start every generation clean.
            engine.clear_cancel();
            if let Some(r) = run.as_mut() {
                r.engine = Some(engine.clone());
            }
        }
        // A Cancel that arrived while the engine was being registered must not
        // start a new generation. Once sd_generate_image is running, a later
        // Cancel takes the native cancellation path instead.
        if cancelled.load(Ordering::SeqCst) {
            return Err("Generation cancelled".into());
        }

        let sink = self.sink.clone();
        let job = job_id.to_string();
        let mut last_emit = Instant::now() - Duration::from_secs(1);
        let mut progress = move |stage: &str, step: i64, total: i64| {
            if last_emit.elapsed() >= Duration::from_millis(100) || (total > 0 && step == total) {
                last_emit = Instant::now();
                sink(WorkerEvent::Progress {
                    job_id: job.clone(),
                    stage: stage.to_string(),
                    step,
                    total,
                });
            }
        };

        let generated = engine.generate(params, &mut progress);
        generated.map(|img| (img, engine.model_name.clone()))
    }

    /// One pass of the idle/VRAM memory monitor. Never touches a model that is
    /// in use: only the cached engine is dropped, and only while no generation
    /// is running. A generation that already holds an `Arc<Engine>` keeps it
    /// alive safely until it finishes.
    fn monitor_tick(self: &Arc<Self>) {
        if self.busy() {
            return;
        }
        // Inspect the cached engine without holding the cache lock during the
        // VRAM query.
        let (engine, idle_for) = {
            let Ok(cache) = self.cache.lock() else { return };
            let Some(c) = cache.as_ref() else { return };
            let idle_for = self
                .last_activity
                .lock()
                .map(|t| t.elapsed())
                .unwrap_or_default();
            (c.engine.clone(), idle_for)
        };

        let mut trigger: Option<(&'static str, String)> = None;
        // GPU models: free VRAM below the reserve means the model is evicted
        // immediately, without waiting for the idle countdown. CPU models
        // report `None` here and only use the time-based unload.
        if let Some((free_bytes, total_bytes)) = engine.device_memory() {
            let free_mb = free_bytes / (1024 * 1024);
            let total_mb = total_bytes / (1024 * 1024);
            if free_mb < LOW_VRAM_FREE_MB {
                trigger = Some((
                    "low_vram",
                    format!(
                        "Unloaded {} from memory: GPU free VRAM is {free_mb}/{total_mb} MB (below the {LOW_VRAM_FREE_MB} MB reserve)",
                        engine.model_name
                    ),
                ));
            }
        }
        if trigger.is_none() && idle_for >= IDLE_UNLOAD_AFTER {
            trigger = Some((
                "idle",
                format!(
                    "Unloaded {} from memory after {}s idle (limit {}s)",
                    engine.model_name,
                    idle_for.as_secs(),
                    IDLE_UNLOAD_AFTER.as_secs()
                ),
            ));
        }
        let Some((reason, message)) = trigger else { return };

        // Re-check under the cache lock and drop only the exact engine we
        // inspected: a new generation may have started meanwhile (possibly
        // with a freshly loaded engine at the same cache slot).
        if self.busy() {
            return;
        }
        let removed = {
            let Ok(mut cache) = self.cache.lock() else { return };
            let same = cache
                .as_ref()
                .map(|c| Arc::ptr_eq(&c.engine, &engine))
                .unwrap_or(false);
            if same && !self.busy() {
                let taken = cache.take();
                // Free the engine context (sd_ctx_free) before acknowledging.
                drop(taken);
                true
            } else {
                false
            }
        };
        if removed {
            // Release our temporary Arc before emitting so the VRAM is already
            // returned when the service receives the notification.
            drop(engine);
            tracing::info!("{message}");
            self.emit(WorkerEvent::Unloaded {
                ok: true,
                reason: reason.to_string(),
                message,
            });
        }
    }
}

/// Start the worker-side memory monitor. It only holds a `Weak<Worker>`, so it
/// exits automatically once the worker is dropped (shutdown / stdin EOF).
fn spawn_memory_monitor(worker: &Arc<Worker>) {
    let weak = Arc::downgrade(worker);
    let spawned = std::thread::Builder::new()
        .name("worker-memory-monitor".into())
        .spawn(move || loop {
            std::thread::sleep(MEMORY_MONITOR_INTERVAL);
            let Some(w) = weak.upgrade() else { break };
            w.monitor_tick();
            // Release the strong reference before sleeping again so the
            // worker can be dropped promptly when `run_stdio` exits.
            drop(w);
        });
    if let Err(e) = spawned {
        tracing::warn!("Failed to start the worker memory monitor: {e}");
    }
}

fn backend_from_engine_dir(dir: &str) -> String {
    std::path::Path::new(dir)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown")
        .to_string()
}

/// Normalize the requested GPU VRAM cap: CPU loads never carry one, GPU loads
/// keep a positive cap (quiet mode) and drop zero/absent values (full mode,
/// where `Engine::load` applies its reserve-based `max_vram`). Kept pure so
/// the engine-cache key behavior is unit-tested.
fn normalize_vram_limit(backend: &str, vram_limit_mb: Option<u32>) -> Option<u32> {
    if backend.eq_ignore_ascii_case("cpu") {
        None
    } else {
        vram_limit_mb.filter(|v| *v > 0)
    }
}

/// Entry point for the `--stdio` worker mode. Returns the process exit code.
pub fn run_stdio() -> i32 {
    let (tx, rx) = mpsc::channel::<String>();
    let writer = std::thread::Builder::new()
        .name("worker-stdout".into())
        .spawn(move || {
            let stdout = std::io::stdout();
            let mut out = stdout.lock();
            while let Ok(line) = rx.recv() {
                if out.write_all(line.as_bytes()).is_err()
                    || out.write_all(b"\n").is_err()
                    || out.flush().is_err()
                {
                    break;
                }
            }
        })
        .ok();

    let tx_sink = tx.clone();
    let sink: EventSink = Arc::new(move |ev: WorkerEvent| {
        let _ = tx_sink.send(ev.to_line());
    });

    let worker = Arc::new(Worker::new(sink));
    spawn_memory_monitor(&worker);
    let _ = tx.send(
        WorkerEvent::Ready {
            version: wallpaper_core::VERSION.to_string(),
            pid: std::process::id(),
        }
        .to_line(),
    );

    let stdin = std::io::stdin();
    let mut clean_shutdown = false;
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !worker.handle(trimmed) {
            clean_shutdown = true;
            break;
        }
    }
    if !clean_shutdown {
        // The service went away (EOF on stdin): cancel any in-flight
        // generation so this worker can exit promptly instead of lingering as
        // an orphan holding model memory.
        let _ = worker.handle(r#"{"type":"Cancel","job_id":""}"#);
    }
    // Give an active generation a chance to stop/finish cleanly. A probe is
    // not cancellable, but it does not block process exit either.
    for _ in 0..1200 {
        if !worker.generating() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    // Drop the worker (it owns a clone of the event sender via `sink`) before
    // joining the writer thread. Otherwise the channel never closes, `join`
    // blocks forever and the worker stays alive after the service exits.
    drop(worker);
    drop(tx);
    if let Some(w) = writer {
        let _ = w.join();
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event_collector() -> (EventSink, Arc<Mutex<Vec<WorkerEvent>>>) {
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink_events = events.clone();
        let sink: EventSink = Arc::new(move |ev| {
            if let Ok(mut list) = sink_events.lock() {
                list.push(ev);
            }
        });
        (sink, events)
    }

    fn wait_probe_result(
        events: &Arc<Mutex<Vec<WorkerEvent>>>,
    ) -> Option<(String, bool, String)> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Ok(list) = events.lock() {
                for ev in list.iter() {
                    if let WorkerEvent::ProbeResult {
                        request_id,
                        ok,
                        message,
                        ..
                    } = ev
                    {
                        return Some((request_id.clone(), *ok, message.clone()));
                    }
                }
            }
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn probe_model_runs_off_the_control_loop_and_ping_stays_responsive() {
        let (sink, events) = event_collector();
        let worker = Arc::new(Worker::new(sink));
        let probe = concat!(
            r#"{"type":"ProbeModel","request_id":"probe-1","#,
            r#""model_path":"Z:/does-not-exist/model.safetensors","#,
            r#""engine_dir":"Z:/does-not-exist/engines/cpu","threads":2}"#
        );
        // Handling the probe request returns immediately; the load/validation
        // runs on the probe thread so Ping is answered on the control thread.
        assert!(worker.handle(probe));
        assert!(worker.handle(r#"{"type":"Ping"}"#));
        {
            let list = events.lock().unwrap();
            assert!(
                list.iter().any(|e| matches!(e, WorkerEvent::Pong)),
                "Ping must be answered synchronously while a probe runs"
            );
        }
        let (id, ok, message) = wait_probe_result(&events).expect("probe result event");
        assert_eq!(id, "probe-1");
        assert!(!ok);
        assert!(message.contains("Model file not found"), "{message}");
        let deadline = Instant::now() + Duration::from_secs(5);
        while worker.busy() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!worker.busy(), "probe flag must clear when the probe finishes");
    }

    #[test]
    fn cancel_is_recorded_while_engine_is_not_loaded_yet() {
        let (sink, events) = event_collector();
        let worker = Arc::new(Worker::new(sink));
        let cancelled = Arc::new(AtomicBool::new(false));
        *worker.running.lock().unwrap() = Some(Running {
            job_id: "job-1".into(),
            cancelled: cancelled.clone(),
            engine: None,
        });
        // During model loading `engine` is still None; Cancel must record the
        // flag (checked once generate_inner finishes loading, without sending
        // a stale cancel into the idle engine) and keep the control loop
        // responsive.
        assert!(worker.busy());
        assert!(worker.handle(r#"{"type":"Cancel","job_id":"job-1"}"#));
        assert!(cancelled.load(Ordering::SeqCst));
        assert!(worker.handle(r#"{"type":"Cancel","job_id":"job-1"}"#));
        assert!(cancelled.load(Ordering::SeqCst));
        assert!(worker.handle(r#"{"type":"Ping"}"#));
        assert!(events
            .lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, WorkerEvent::Pong)));
        *worker.running.lock().unwrap() = None;
        assert!(!worker.busy());
    }

    #[test]
    fn vram_limit_is_cpu_free_and_gpu_preserving() {
        assert_eq!(normalize_vram_limit("cpu", Some(3072)), None);
        assert_eq!(normalize_vram_limit("CPU", Some(1024)), None);
        assert_eq!(normalize_vram_limit("vulkan", Some(3072)), Some(3072));
        assert_eq!(normalize_vram_limit("cuda", None), None);
        assert_eq!(normalize_vram_limit("vulkan", Some(0)), None);
    }
}
