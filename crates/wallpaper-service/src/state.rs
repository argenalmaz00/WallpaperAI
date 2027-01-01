//! Shared in-memory state owned by the background service.

use crate::runner::JobCommand;
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use wallpaper_core::*;

pub struct AppState {
    pub started: Instant,
    pub app_home: PathBuf,
    pub settings: Mutex<SettingsStore>,
    pub db: Db,
    pub inner: Mutex<Inner>,
    pub job_tx: mpsc::UnboundedSender<JobCommand>,
    pub user_data: PathBuf,
    /// Folder where generated images are written (`Pictures\Wallpaper AI`).
    pub images_dir: PathBuf,
    pub sys: Mutex<sysinfo::SystemSampler>,
    pub app_metrics: Mutex<crate::appmetrics::AppMetricsSampler>,
    pub probe_cache: crate::winsession::ProbeCache,
    /// Short-lived cache of whether the installed CUDA engine exposes a usable
    /// CUDA device in the active user session (including negative results, so
    /// a failing probe is not re-run on every status/metrics call).
    pub cuda_probe_cache: Mutex<std::collections::HashMap<String, (Instant, bool)>>,
    /// Backend-fallback warnings already logged, so periodic status polls do
    /// not repeat the same WARN line on every tick.
    pub backend_warned: Mutex<std::collections::HashSet<String>>,
    /// Set to `true` once the heavy startup phase ([`Self::initialize`]) has
    /// finished. Starts `false`; while false the IPC server only answers Ping.
    ready: AtomicBool,
}

#[derive(Default)]
pub struct Inner {
    /// Pending jobs sorted by priority (desc) then creation time (asc).
    pub queue: Vec<Job>,
    pub active: Option<Job>,
    pub last_completed: Option<Job>,
    pub worker: WorkerStatus,
    pub scheduler_paused: bool,
    pub pending_actions: VecDeque<WallpaperAction>,
    pub inflight: BTreeMap<String, WallpaperAction>,
    pub wallpaper: WallpaperStatus,
    pub agent_last_seen: Option<Instant>,
    /// Latest poll information per desktop session.
    pub agents: BTreeMap<u32, AgentSession>,
    /// Interactive user that currently owns background/scheduled work.
    pub owner_session: Option<u32>,
    pub owner_user: String,
    /// Session and user that enqueued each job (None = unknown / not tied to a
    /// session, e.g. an API call before any interactive user was known).
    pub job_owner_session: BTreeMap<String, Option<u32>>,
    pub job_owner_user: BTreeMap<String, Option<String>>,
    pub monitors: Vec<MonitorInfo>,
    pub previous_wallpapers: BTreeMap<String, String>,
    /// Fit mode recorded with `previous_wallpapers`.
    pub previous_fit: Option<String>,
    pub rotation_index: usize,
    pub device_summary: String,
    pub model_summary: String,
    /// Per-schedule pre-run condition wait reasons (enabled, due, blocked).
    pub schedule_waits: BTreeMap<String, ScheduleWaitReason>,
    pub shutdown: bool,
    /// Until when new generation jobs and schedule runs are blocked because
    /// the GUI is launching an application update installer
    /// (`UPDATE_INSTALL_GUARD { lock: true }`). `None` = not locked.
    pub update_install_until: Option<Instant>,
}

#[derive(Clone, Default)]
pub struct AgentSession {
    pub user: String,
    pub last_seen: Option<Instant>,
    pub idle_secs: u64,
    pub locked: bool,
}

impl AgentSession {
    pub fn is_online(&self) -> bool {
        self.last_seen
            .map(|t| t.elapsed().as_secs() < 15)
            .unwrap_or(false)
    }
}

impl Inner {
    pub fn agent_online(&self) -> bool {
        self.agents.values().any(|a| a.is_online())
    }

    /// True while an application update installer launch holds the lock.
    /// Expired locks are cleared lazily so a cancelled UAC prompt or a failed
    /// installer launch never blocks generation forever.
    pub fn update_install_locked(&mut self) -> bool {
        match self.update_install_until {
            Some(until) if Instant::now() < until => true,
            Some(_) => {
                self.update_install_until = None;
                false
            }
            None => false,
        }
    }
}

/// Snapshot of who is using the interactive desktop and which power policy
/// applies to background (quiet/scheduled) generation.
#[derive(Clone, Debug, Default)]
pub struct Presence {
    pub has_user: bool,
    pub active_user: String,
    pub session_id: Option<u32>,
    pub locked: bool,
    pub idle_secs: u64,
    /// True when the user is away or the desktop is locked while a user is
    /// still signed in: background jobs run at full power (all resource
    /// checks are still enforced).
    pub boost: bool,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum OwnerChange {
    Unchanged,
    Acquired { user: String, session: u32 },
    Switched { from: String, to: String, cancelled: usize },
    NoUser { from: String, cancelled: usize },
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub fn short_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..8].to_string()
}

/// Compare two directory paths, resolving canonical spellings when both exist
/// (handles Windows case-insensitivity and alternate separators).
fn same_dir(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => a == b,
    }
}

impl AppState {
    /// Fast startup phase: migrates legacy data, loads settings, opens the
    /// database, recovers interrupted jobs and builds the state object.
    ///
    /// No directory scans, engine probes or history pruning run here; that
    /// heavy work happens in [`Self::initialize`] after the IPC pipe is
    /// already accepting connections. Only opening the database is fatal.
    pub fn new(
        app_home: PathBuf,
        user_data: PathBuf,
        job_tx: mpsc::UnboundedSender<JobCommand>,
    ) -> Result<Arc<Self>, String> {
        // Older builds kept data in %LocalAppData%\WallpaperAI. Move it into
        // the shared %ProgramData%\WallpaperAI folder (and old images into the
        // Pictures output folder) before opening settings and the database.
        let legacy_root = paths::legacy_user_data_dir();
        paths::migrate_legacy_data();
        std::fs::create_dir_all(&user_data).map_err(|e| format!("create data dir: {e}"))?;
        let images_dir = paths::images_dir();
        let settings_path = user_data.join("settings.json");
        let mut store = if settings_path.exists() {
            SettingsStore::load_from(settings_path)
        } else {
            SettingsStore::load()
        };
        if let Some(legacy) = &legacy_root {
            let mut settings = store.get().clone();
            let mut changed = false;
            for lora in &mut settings.default_loras {
                if let Some(path) = paths::rewrite_legacy_path(&lora.path, legacy, &user_data, &images_dir) {
                    lora.path = path;
                    changed = true;
                }
            }
            if changed {
                let _ = store.set(settings);
            }
        }
        let db = Db::open(&user_data.join("wallpaper.db"))
            .map_err(|e| format!("open database: {e}"))?;
        if let Some(legacy) = &legacy_root {
            let rewritten = db.rewrite_legacy_paths(legacy, &user_data, &images_dir);
            if rewritten > 0 {
                tracing::info!("Migrated {rewritten} stored path(s) from legacy user data");
            }
        }
        let recovered = db.recover_interrupted_jobs();
        if recovered > 0 {
            tracing::warn!("Marked {recovered} interrupted job(s) from a previous run");
        }
        let app_metrics = crate::appmetrics::AppMetricsSampler::new(vec![app_home.clone(), user_data.clone()]);
        let state = Arc::new(Self {
            started: Instant::now(),
            app_home,
            settings: Mutex::new(store),
            db,
            inner: Mutex::new(Inner::default()),
            job_tx,
            user_data,
            images_dir,
            sys: Mutex::new(sysinfo::SystemSampler::new()),
            app_metrics: Mutex::new(app_metrics),
            probe_cache: Mutex::new(std::collections::HashMap::new()),
            cuda_probe_cache: Mutex::new(std::collections::HashMap::new()),
            backend_warned: Mutex::new(std::collections::HashSet::new()),
            ready: AtomicBool::new(false),
        });
        Ok(state)
    }

    /// Heavy startup phase, run after the IPC pipe is already accepting
    /// connections: creates the configured folders, registers model/LoRA
    /// files that are present on disk, resolves the default model, refreshes
    /// the status summaries (which probes the installed engines) and enforces
    /// the history limit.
    ///
    /// Every step is best-effort and only logs failures, so the caller can
    /// always mark the state ready afterwards; a non-critical problem must
    /// never leave the control pipe permanently in the `starting` state.
    pub fn initialize(&self) {
        let started = Instant::now();
        for d in ["models", "loras", "logs", "tmp"] {
            let _ = std::fs::create_dir_all(self.user_data.join(d));
        }
        if let Err(e) = std::fs::create_dir_all(&self.images_dir) {
            tracing::warn!(
                "Could not create images folder {}: {e}",
                self.images_dir.display()
            );
        }
        let settings = self.settings_snapshot();
        let resolved_models_dir = paths::resolve_models_dir(&self.user_data, &settings);
        let resolved_loras_dir = paths::resolve_loras_dir(&self.user_data, &settings);
        let resolved_images_dir = paths::resolve_images_dir(&settings);
        // Resolve and prepare the configured library folders (custom absolute
        // paths from settings, or the default folders under user_data).
        for (label, dir) in [
            ("models", &resolved_models_dir),
            ("loras", &resolved_loras_dir),
            ("images", &resolved_images_dir),
        ] {
            if let Err(e) = std::fs::create_dir_all(dir) {
                tracing::warn!(
                    "Could not create configured {label} folder {}: {e}; continuing",
                    dir.display()
                );
            }
        }
        // Register model/LoRA files that are present on disk in the configured
        // folders but not in the DB yet.
        self.scan_models_dir(&resolved_models_dir);
        self.scan_loras_dir(&resolved_loras_dir);
        let mut store = self.settings.lock().unwrap().clone();
        self.ensure_default_model(&mut store);
        self.refresh_summaries();
        self.enforce_history_limit();
        tracing::info!(
            "Startup initialization finished in {} ms",
            started.elapsed().as_millis()
        );
    }

    /// Whether the heavy startup phase has completed. While this is `false`
    /// the IPC server only answers `Ping` and rejects every other request
    /// with the `starting` error code.
    pub fn is_ready(&self) -> bool {
        self.ready.load(Ordering::Acquire)
    }

    /// Mark the heavy startup phase as finished so the IPC server dispatches
    /// requests normally.
    pub fn mark_ready(&self) {
        self.ready.store(true, Ordering::Release);
    }

    /// Prune history rows and their image files beyond the configured
    /// `history_limit`. Returns the number of removed history entries.
    pub fn enforce_history_limit(&self) -> usize {
        let limit = self.settings_snapshot().history_limit;
        if limit == 0 {
            return 0;
        }
        let removed = self.db.prune_history(limit);
        if removed.is_empty() {
            return 0;
        }
        let images_dir = self.images_dir();
        let mut files_deleted = 0usize;
        for rec in &removed {
            let p = PathBuf::from(&rec.image_path);
            if p.starts_with(&images_dir) && std::fs::remove_file(&p).is_ok() {
                files_deleted += 1;
            }
        }
        tracing::info!(
            "History limit {limit}: removed {} old history entr{} and deleted {} image file(s)",
            removed.len(),
            if removed.len() == 1 { "y" } else { "ies" },
            files_deleted
        );
        removed.len()
    }

    pub fn models_dir(&self) -> PathBuf {
        let settings = self.settings_snapshot();
        paths::resolve_models_dir(&self.user_data, &settings)
    }

    pub fn loras_dir(&self) -> PathBuf {
        let settings = self.settings_snapshot();
        paths::resolve_loras_dir(&self.user_data, &settings)
    }

    fn scan_loras_dir(&self, dir: &Path) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for entry in rd.flatten() {
            let path = entry.path();
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if !matches!(ext.as_str(), "safetensors" | "ckpt" | "pt" | "pth" | "gguf" | "bin") {
                continue;
            }
            let p = path.to_string_lossy().to_string();
            if self.db.get_lora_by_path(&p).is_none() {
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                let rec = LoraRecord {
                    id: new_id(),
                    name: path
                        .file_stem()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_else(|| "LoRA".into()),
                    file_name: path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string(),
                    path: p,
                    size_bytes: size,
                    status: "unverified".into(),
                    message: "Found in the loras folder; validated by the engine when used".into(),
                    added_at: now_rfc3339(),
                };
                let _ = self.db.upsert_lora(&rec);
            }
        }
    }

    /// Resolve library references to absolute, existing LoRA files.
    pub fn resolve_loras(&self, refs: &[LoraRef]) -> Result<Vec<LoraRef>, String> {
        let mut out = Vec::with_capacity(refs.len());
        for r in refs {
            let mut r = r.clone();
            let path = if !r.lora_id.trim().is_empty() {
                match self.db.get_lora(r.lora_id.trim()) {
                    Some(rec) => rec.path,
                    None if !r.path.trim().is_empty() => r.path.trim().to_string(),
                    None => {
                        return Err(format!(
                            "LoRA adapter '{}' is no longer in the library; import it again",
                            r.lora_id
                        ))
                    }
                }
            } else {
                r.path.trim().to_string()
            };
            if path.is_empty() || !Path::new(&path).is_file() {
                return Err(format!(
                    "LoRA file is missing: {} (import the adapter again on the Models page)",
                    if path.is_empty() { r.lora_id.as_str() } else { path.as_str() }
                ));
            }
            r.path = path;
            out.push(r);
        }
        Ok(out)
    }

    /// Desktop resolution the "fit to desktop" post-process targets: the
    /// primary monitor reported by the interactive agent, else the primary
    /// screen of the current process desktop.
    pub fn desktop_target_size(&self) -> Option<(u32, u32)> {
        {
            let inner = self.inner.lock().unwrap();
            if let Some(m) = inner
                .monitors
                .iter()
                .find(|m| m.primary && m.width >= 64 && m.height >= 64)
                .or_else(|| inner.monitors.iter().find(|m| m.width >= 64 && m.height >= 64))
            {
                return Some((m.width as u32, m.height as u32));
            }
        }
        sysinfo::primary_screen_size()
    }

    pub fn images_dir(&self) -> PathBuf {
        let settings = self.settings_snapshot();
        paths::resolve_images_dir(&settings)
    }

    /// Scan the current models and LoRAs folders for files added outside the
    /// Import flow (for example copied in with Explorer). New entries are
    /// registered as `unverified`; the first model also becomes the default
    /// when none is selected yet. Returns `(new_models, new_loras)`.
    pub fn rescan_library(&self) -> (usize, usize) {
        let settings = self.settings_snapshot();
        let models_dir = paths::resolve_models_dir(&self.user_data, &settings);
        let loras_dir = paths::resolve_loras_dir(&self.user_data, &settings);
        let before_models = self.db.list_models().len();
        let before_loras = self.db.list_loras().len();
        self.scan_models_dir(&models_dir);
        self.scan_loras_dir(&loras_dir);
        let after_models = self.db.list_models().len();
        let after_loras = self.db.list_loras().len();
        let new_models = after_models.saturating_sub(before_models);
        let new_loras = after_loras.saturating_sub(before_loras);
        if new_models > 0 {
            let mut store = self.settings.lock().unwrap().clone();
            self.ensure_default_model(&mut store);
        }
        if new_models > 0 || new_loras > 0 {
            self.refresh_summaries();
            tracing::info!(
                "Library folder scan found {new_models} new model(s) and {new_loras} new LoRA(s)"
            );
        }
        (new_models, new_loras)
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.user_data.join("logs")
    }

    fn scan_models_dir(&self, dir: &Path) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for entry in rd.flatten() {
            let path = entry.path();
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if !matches!(ext.as_str(), "gguf" | "safetensors" | "ckpt") {
                continue;
            }
            let p = path.to_string_lossy().to_string();
            if self.db.get_model_by_path(&p).is_none() {
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                let rec = ModelRecord {
                    id: new_id(),
                    file_name: path.file_name().unwrap_or_default().to_string_lossy().to_string(),
                    path: p,
                    size_bytes: size,
                    family: String::new(),
                    status: "unverified".into(),
                    message: "Found in the models folder; will be validated on first use".into(),
                    added_at: now_rfc3339(),
                    is_default: false,
                    loras: Vec::new(),
                };
                let _ = self.db.upsert_model(&rec);
            }
        }
    }

    fn ensure_default_model(&self, store: &mut SettingsStore) {
        let models = self.db.list_models();
        if models.is_empty() {
            return;
        }
        let mut settings = store.get().clone();
        let valid = !settings.default_model_id.is_empty()
            && models.iter().any(|m| m.id == settings.default_model_id);
        if !valid {
            let pick = models
                .iter()
                .find(|m| m.status == "ready")
                .or_else(|| models.iter().find(|m| m.status == "unverified"))
                .or_else(|| models.first());
            if let Some(m) = pick {
                settings.default_model_id = m.id.clone();
                let _ = store.set(settings);
                if let Ok(mut guard) = self.settings.lock() {
                    *guard = store.clone();
                }
            }
        }
    }

    pub fn refresh_summaries(&self) {
        let settings = self.settings_snapshot();
        let mut inner = self.inner.lock().unwrap();
        let model = self.resolve_model(&settings, None);
        inner.model_summary = match model {
            Some(m) => format!(
                "{} ({:.0} MB, {})",
                m.file_name,
                m.size_bytes as f64 / 1_048_576.0,
                if m.status.is_empty() { "unverified" } else { &m.status }
            ),
            None => "No model imported".into(),
        };
        let (backend, _dir) = self.resolve_backend(&settings, None);
        let device_count = self.available_devices().len();
        inner.device_summary = format!(
            "{} ({} device{})",
            backend,
            device_count,
            if device_count == 1 { "" } else { "s" }
        );
    }

    /// Preferred interactive session for spawning a worker or a probe. Never
    /// blocks on the state lock: callers such as `refresh_summaries` already
    /// hold it, in which case WTS session ranking simply runs without a
    /// preferred hint.
    fn preferred_session_nonblocking(&self) -> Option<u32> {
        match self.inner.try_lock() {
            Ok(inner) => Self::interactive_from_inner(&inner).map(|(sid, _)| sid),
            Err(_) => None,
        }
    }

    fn cross_session_probe(&self, backend_key: &str, preferred: Option<u32>) -> bool {
        backend_key != "cpu"
            && crate::winsession::current_session_id() == 0
            && !crate::winsession::user_sessions_for_service(preferred).is_empty()
    }

    /// Enumerate the devices of one engine build.
    ///
    /// GPU engines are probed by a short-lived worker process in an active
    /// interactive user session when the service runs in session 0 (GPU-PV
    /// drivers only expose the GPU there); CPU and console-mode runs probe
    /// in-process. Results are cached briefly to keep UI queries cheap.
    pub fn probe_engine(&self, engine_dir: &Path, backend_key: &str) -> Result<Vec<DeviceInfo>, String> {
        let preferred = self.preferred_session_nonblocking();
        if !self.cross_session_probe(backend_key, preferred) {
            return wallpaper_inference::probe_devices(engine_dir, backend_key);
        }
        crate::winsession::cached_probe(
            &self.probe_cache,
            &self.app_home,
            engine_dir,
            backend_key,
            std::time::Duration::from_secs(6),
            preferred,
        )
    }

    /// Like [`Self::probe_engine`] but always refreshes a cross-session probe
    /// (used for the pre-flight VRAM check right before a job starts).
    pub fn probe_engine_fresh(&self, engine_dir: &Path, backend_key: &str) -> Result<Vec<DeviceInfo>, String> {
        let preferred = self.preferred_session_nonblocking();
        self.probe_engine_fresh_in(engine_dir, backend_key, preferred)
    }

    /// Fresh probe with an explicit preferred session (the job runner passes
    /// the presence snapshot it resolved for the job).
    pub fn probe_engine_fresh_in(
        &self,
        engine_dir: &Path,
        backend_key: &str,
        preferred: Option<u32>,
    ) -> Result<Vec<DeviceInfo>, String> {
        if !self.cross_session_probe(backend_key, preferred) {
            return wallpaper_inference::probe_devices(engine_dir, backend_key);
        }
        let res = crate::winsession::probe_engine_in_user_session(
            &self.app_home,
            engine_dir,
            backend_key,
            preferred,
        );
        if let Ok(v) = &res {
            self.probe_cache.lock().unwrap().insert(
                engine_dir.to_string_lossy().to_string(),
                (Instant::now(), v.clone()),
            );
        }
        res
    }

    pub fn available_devices(&self) -> Vec<DeviceInfo> {
        let mut out = Vec::new();
        for key in ["vulkan", "cuda", "cpu"] {
            let dir = self.app_home.join("engines").join(key);
            if dir.join("stable-diffusion.dll").is_file() {
                let mut devs = self.probe_engine(&dir, key).unwrap_or_default();
                for d in &mut devs {
                    d.available = true;
                }
                out.extend(devs);
                // Only report the first installed backend's devices for `auto`.
                if !out.is_empty() {
                    break;
                }
            }
        }
        out
    }

    pub fn settings_snapshot(&self) -> Settings {
        self.settings.lock().unwrap().get().clone()
    }

    pub fn update_settings(&self, new_settings: Settings) -> Result<Settings, String> {
        let mut new_settings = new_settings;
        new_settings.sanitize();
        let old = self.settings_snapshot();
        let old_models_dir = paths::resolve_models_dir(&self.user_data, &old);
        let old_loras_dir = paths::resolve_loras_dir(&self.user_data, &old);
        let new_models_dir = paths::resolve_models_dir(&self.user_data, &new_settings);
        let new_loras_dir = paths::resolve_loras_dir(&self.user_data, &new_settings);
        let new_images_dir = paths::resolve_images_dir(&new_settings);
        // Prepare the chosen folders before committing so an unavailable drive
        // or an invalid target never replaces the working configuration.
        for (label, dir) in [
            ("models", &new_models_dir),
            ("loras", &new_loras_dir),
            ("images", &new_images_dir),
        ] {
            std::fs::create_dir_all(dir).map_err(|e| {
                format!("Failed to create the {label} folder {}: {e}", dir.display())
            })?;
        }
        {
            let mut store = self.settings.lock().unwrap();
            store.set(new_settings)?;
        }
        let snap = self.settings_snapshot();
        self.refresh_summaries();
        self.enforce_history_limit();
        if !same_dir(&old_models_dir, &new_models_dir) || !same_dir(&old_loras_dir, &new_loras_dir) {
            tracing::info!(
                "Library folders changed (models: {} -> {}, loras: {} -> {}); rescanning",
                old_models_dir.display(),
                new_models_dir.display(),
                old_loras_dir.display(),
                new_loras_dir.display()
            );
            self.rescan_library();
        }
        Ok(snap)
    }

    // ---------------- interactive user / presence / multi-user ----------------

    /// Determine the interactive user from WTS session state and online agents.
    /// Prefers the active console session when it has a signed-in user; then
    /// the most recently seen online agent (RDP sessions); finally any active
    /// terminal-services session that has a signed-in user (for example an
    /// RDP logon while the physical console sits at the logon screen with no
    /// user).
    fn interactive_from_inner(inner: &Inner) -> Option<(u32, String)> {
        let online: Vec<(u32, &AgentSession)> = inner
            .agents
            .iter()
            .filter(|(_, a)| a.is_online() && !a.user.is_empty())
            .map(|(sid, a)| (*sid, a))
            .collect();
        if let Some(console) = sysinfo::active_console_session() {
            let console_user = online
                .iter()
                .find(|(sid, _)| *sid == console)
                .map(|(_, a)| a.user.clone())
                .or_else(|| sysinfo::session_user(console));
            if let Some(user) = console_user.filter(|u| !u.is_empty()) {
                return Some((console, user));
            }
        }
        if let Some((sid, agent)) = online.iter().max_by_key(|(_, a)| a.last_seen) {
            return Some((*sid, agent.user.clone()));
        }
        for sid in sysinfo::active_user_sessions(None) {
            if let Some(user) = sysinfo::session_user(sid).filter(|u| !u.is_empty()) {
                return Some((sid, user));
            }
        }
        None
    }

    /// Current presence snapshot (who is signed in, locked/idle state and
    /// whether background jobs should run at full power).
    pub fn presence(&self) -> Presence {
        let away_secs = self.settings_snapshot().away_minutes.max(1) as u64 * 60;
        let inner = self.inner.lock().unwrap();
        let now = Instant::now();
        let Some((sid, user)) = Self::interactive_from_inner(&inner) else {
            return Presence {
                detail: "No interactive user signed in".into(),
                ..Default::default()
            };
        };
        let agent = inner
            .agents
            .get(&sid)
            .filter(|a| a.last_seen.map(|t| now.duration_since(t).as_secs() < 15).unwrap_or(false));
        let (locked, idle_secs) = if let Some(a) = agent {
            (a.locked, a.idle_secs)
        } else {
            let locked = sysinfo::session_locked(sid).unwrap_or(false);
            let idle = if sysinfo::current_session_id() == sid {
                sysinfo::idle_seconds()
            } else {
                0
            };
            (locked, idle)
        };
        let (boost, detail) = if locked {
            (
                true,
                format!("Desktop locked ({user} signed in) — background jobs use full power"),
            )
        } else if idle_secs >= away_secs {
            (
                true,
                format!("User away for {idle_secs}s — background jobs use full power"),
            )
        } else {
            (
                false,
                format!("User active (idle {idle_secs}s) — quiet limits apply to background jobs"),
            )
        };
        Presence {
            has_user: true,
            active_user: user,
            session_id: Some(sid),
            locked,
            idle_secs,
            boost,
            detail,
        }
    }

    /// Re-evaluate the interactive user and react to sign-in/sign-out/user
    /// switches. Background jobs of a previous user are cancelled and queued
    /// wallpaper actions for the old desktop are dropped.
    pub fn sync_owner(&self) -> OwnerChange {
        let mut inner = self.inner.lock().unwrap();
        self.sync_owner_locked(&mut inner)
    }

    fn sync_owner_locked(&self, inner: &mut Inner) -> OwnerChange {
        let cur = Self::interactive_from_inner(inner);
        let prev_sid = inner.owner_session;
        let prev_user = inner.owner_user.clone();
        let had_prev = prev_sid.is_some() || !prev_user.is_empty();
        match (had_prev, cur) {
            (true, None) => {
                let cancelled = self.cancel_background_locked(
                    inner,
                    "A user signed out; background job of the previous user was cancelled",
                );
                inner.pending_actions.clear();
                inner.inflight.clear();
                inner.wallpaper.pending = false;
                let from = format!("{prev_user} (session {prev_sid:?})");
                inner.owner_session = None;
                inner.owner_user.clear();
                tracing::info!("Interactive user signed out: {from}; cancelled {cancelled} background job(s); scheduler paused until a user signs in");
                OwnerChange::NoUser { from, cancelled }
            }
            (true, Some((csid, cuser))) if prev_sid != Some(csid) || prev_user != cuser => {
                let cancelled = self.cancel_background_locked(
                    inner,
                    "Another user signed in; background job of the previous user was cancelled",
                );
                inner.pending_actions.clear();
                inner.inflight.clear();
                inner.wallpaper.pending = false;
                let from = format!("{prev_user} (session {prev_sid:?})");
                let to = format!("{cuser} (session {csid})");
                inner.owner_session = Some(csid);
                inner.owner_user = cuser;
                tracing::info!("Interactive user switched: {from} -> {to}; cancelled {cancelled} background job(s); scheduler now serves the new user");
                OwnerChange::Switched { from, to, cancelled }
            }
            (false, Some((csid, cuser))) => {
                inner.owner_session = Some(csid);
                inner.owner_user = cuser.clone();
                tracing::info!("Interactive user: {cuser} (session {csid})");
                OwnerChange::Acquired { user: cuser, session: csid }
            }
            _ => OwnerChange::Unchanged,
        }
    }

    /// Cancel queued background jobs and request cancellation of the active
    /// background job (if any). Manual GUI jobs are left untouched.
    fn cancel_background_locked(&self, inner: &mut Inner, reason: &str) -> usize {
        let mut cancelled = 0usize;
        let mut keep = Vec::with_capacity(inner.queue.len());
        for mut job in inner.queue.drain(..) {
            if job.params.is_background() {
                job.status = JobStatus::Cancelled;
                job.finished_at = Some(now_rfc3339());
                job.error = Some(reason.to_string());
                job.stage = "cancelled".into();
                let _ = self.db.upsert_job(&job);
                cancelled += 1;
            } else {
                keep.push(job);
            }
        }
        inner.queue = keep;
        let active_bg = inner
            .active
            .as_ref()
            .filter(|j| j.params.is_background())
            .map(|j| j.id.clone());
        if let Some(id) = active_bg {
            let _ = self.job_tx.send(crate::runner::JobCommand::Cancel { job_id: id });
            cancelled += 1;
        }
        cancelled
    }

    /// Whether the job that is finishing may apply its wallpaper to the
    /// current desktop. Jobs tagged with another user's session or user name
    /// must not touch the desktop of a user who has since signed in (this also
    /// covers a logoff/logon that reuses the same session id).
    pub fn can_apply_for_job(&self, job_id: &str) -> bool {
        let inner = self.inner.lock().unwrap();
        let Some((sid, user)) = Self::interactive_from_inner(&inner) else {
            return false;
        };
        if let Some(owner) = inner.job_owner_session.get(job_id).copied().flatten() {
            if owner != sid {
                return false;
            }
        }
        if let Some(owner) = inner.job_owner_user.get(job_id).and_then(|u| u.as_deref()) {
            if !owner.is_empty() && !owner.eq_ignore_ascii_case(&user) {
                return false;
            }
        }
        true
    }

    /// Path of the model file selected for a job/settings.
    pub fn resolve_model(&self, settings: &Settings, override_id: Option<&str>) -> Option<ModelRecord> {
        let id = override_id
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| settings.default_model_id.clone());
        if !id.is_empty() {
            if let Some(m) = self.db.get_model(&id) {
                if Path::new(&m.path).is_file() {
                    return Some(m);
                }
                tracing::warn!("Model {} is missing on disk: {}", m.file_name, m.path);
            }
        }
        let models = self.db.list_models();
        models
            .iter()
            .find(|m| m.status == "ready" && Path::new(&m.path).is_file())
            .or_else(|| models.iter().find(|m| Path::new(&m.path).is_file()))
            .cloned()
    }

    /// `(backend_key, engine_dir)`. `auto` prefers gpu builds when installed.
    pub fn resolve_backend(&self, settings: &Settings, override_backend: Option<&str>) -> (String, PathBuf) {
        // Explicit per-job override: "auto" means automatic engine preference
        // (installed GPU build first); None/empty falls back to the global
        // setting.
        let want = match override_backend.map(str::trim) {
            Some(s) if !s.is_empty() => s.to_ascii_lowercase(),
            _ => settings.backend.trim().to_ascii_lowercase(),
        };
        let keys = backend_candidates(&want);
        let installed = |k: &str| {
            self.app_home
                .join("engines")
                .join(k)
                .join("stable-diffusion.dll")
                .is_file()
        };
        let cuda_usable = |k: &str| self.cuda_engine_usable(k);
        let Some(k) = pick_backend(&keys, &installed, &cuda_usable) else {
            let fallback = keys.first().copied().unwrap_or("cpu");
            return (fallback.to_string(), self.app_home.join("engines").join(fallback));
        };
        if k != "cuda" && keys.contains(&"cuda") {
            // Selecting CUDA (or auto preferring it) still generates an image
            // by using the next installed engine; the worker reports the
            // actual backend in the completed job/history, never a faked
            // "cuda" label. Log the warning once per configuration instead of
            // on every status poll.
            let (warn_key, message) = if installed("cuda") {
                (
                    format!("cuda-device-unusable->{k}"),
                    format!(
                        "CUDA inference engine is installed but exposes no usable CUDA device in the active session; using the '{k}' engine instead (the job history records the actual backend)"
                    ),
                )
            } else if want == "cuda" {
                (
                    format!("cuda-engine-missing->{k}"),
                    format!(
                        "CUDA inference engine is not installed; using the '{k}' engine instead (the job history records the actual backend)"
                    ),
                )
            } else {
                (String::new(), String::new())
            };
            if !warn_key.is_empty() {
                let first = self.backend_warned.lock().unwrap().insert(warn_key);
                if first {
                    tracing::warn!("{message}");
                }
            }
        }
        let dir = self.app_home.join("engines").join(k);
        (k.to_string(), dir)
    }

    /// Whether an installed CUDA engine can actually run here.
    ///
    /// An installed CUDA engine that exposes no CUDA device in the active user
    /// session (for example on a Hyper-V GPU-PV guest where `cuInit` fails) is
    /// skipped like a missing engine, so `auto` and explicit `cuda` requests
    /// fall back to the installed Vulkan (then CPU) engine instead of failing.
    /// Without an interactive user session there is nothing representative to
    /// probe (and no GPU job could run anyway), so the engine is assumed
    /// usable and the runner's pre-flight reports the missing GPU device.
    fn cuda_engine_usable(&self, k: &str) -> bool {
        if crate::winsession::current_session_id() == 0
            && crate::winsession::user_sessions_for_service(None).is_empty()
        {
            return true;
        }
        let dir = self.app_home.join("engines").join(k);
        let key = dir.to_string_lossy().to_string();
        if let Some((t, usable)) = self.cuda_probe_cache.lock().unwrap().get(&key) {
            if t.elapsed() < std::time::Duration::from_secs(30) {
                return *usable;
            }
        }
        let usable = match self.probe_engine(&dir, k) {
            Ok(devs) => devs.iter().any(|d| d.backend.eq_ignore_ascii_case("cuda")),
            Err(_) => false,
        };
        self.cuda_probe_cache
            .lock()
            .unwrap()
            .insert(key, (Instant::now(), usable));
        usable
    }

    pub fn resolve_device(
        &self,
        settings: &Settings,
        requested: Option<&str>,
        backend_key: &str,
    ) -> Result<String, String> {
        let want = effective_device_request(backend_key, requested, &settings.device);
        if want.is_empty() {
            return Ok(String::new());
        }
        let dir = self.app_home.join("engines").join(backend_key);
        if !dir.join("stable-diffusion.dll").is_file() {
            return Ok(String::new());
        }
        let devices = self.probe_engine(&dir, backend_key)?;
        // Only devices that actually belong to the selected backend may match:
        // a GPU engine build also lists the CPU device, and `device = "CPU"`
        // on a GPU backend must never silently run on the CPU while being
        // labelled as GPU.
        let d = match_backend_device(&devices, backend_key, want)?;
        Ok(d.name.clone())
    }

    /// Pre-enqueue memory feasibility check for a set of generation params.
    ///
    /// Returns `Some(reason)` only when the job cannot start at all: neither
    /// the resolved backend nor the CPU fallback has enough free memory (or
    /// the CPU engine is missing for a CPU-resolved job). Returns `None` when
    /// the resolved backend is viable *or* when a GPU job can automatically
    /// fall back to the CPU backend (`enqueue_job` performs that switch and
    /// reports hard errors). Independent of quiet mode / presence boost:
    /// memory safety always applies.
    pub fn memory_refusal(&self, params: &GenerationParams) -> Option<String> {
        let settings = self.settings_snapshot();
        let model = self.resolve_model(&settings, Some(&params.model_id))?;
        let (backend_key, engine_dir) = self.resolve_backend(&settings, params.backend.as_deref());
        if !engine_dir.join("stable-diffusion.dll").is_file() {
            // Let the normal enqueue path report the missing engine.
            return None;
        }
        let presence = self.presence();
        let (_total, avail_ram_mb) = sysinfo::quick_memory_mb();
        match self.memory_decision(
            &settings,
            params,
            model.size_bytes,
            &backend_key,
            &engine_dir,
            &presence,
            avail_ram_mb,
        ) {
            MemoryDecision::Refuse(reason) => Some(reason),
            MemoryDecision::Run | MemoryDecision::FallbackToCpu(_) => None,
        }
    }

    /// Gather live memory/engine facts for a resolved backend and evaluate the
    /// pure [`decide_memory`] decision.
    #[allow(clippy::too_many_arguments)]
    fn memory_decision(
        &self,
        settings: &Settings,
        params: &GenerationParams,
        model_size_bytes: u64,
        backend_key: &str,
        engine_dir: &Path,
        presence: &Presence,
        avail_ram_mb: u64,
    ) -> MemoryDecision {
        let cpu_installed = self
            .app_home
            .join("engines")
            .join("cpu")
            .join("stable-diffusion.dll")
            .is_file();
        let requested =
            effective_device_request(backend_key, params.device.as_deref(), &settings.device).to_string();
        let gpu_probe = if backend_key.eq_ignore_ascii_case("cpu") {
            None
        } else {
            Some(self.probe_engine_fresh_in(engine_dir, backend_key, presence.session_id))
        };
        decide_memory(
            backend_key,
            params,
            model_size_bytes,
            gpu_probe.as_ref(),
            &requested,
            avail_ram_mb,
            cpu_installed,
        )
    }

    pub fn queue_len(&self) -> usize {
        self.inner.lock().unwrap().queue.len()
    }

    /// Evaluate the application update install guard under the state lock and,
    /// when `lock` is true and installation is allowed, acquire the install
    /// lock. While locked, `enqueue_job` refuses new work and the scheduler
    /// skips its ticks, so a generation cannot start between this check and
    /// the installer replacing the binaries. An already-held (non-expired)
    /// lock is simply renewed: the schedules frozen by that lock must not
    /// block a retry after the user dismissed the UAC prompt.
    pub fn update_install_guard(&self, lock: bool) -> UpdateInstallGuard {
        let schedules = self.db.list_schedules();
        let now = chrono::Local::now();
        let mut inner = self.inner.lock().unwrap();
        if inner.update_install_locked() {
            if lock {
                inner.update_install_until =
                    Some(Instant::now() + Duration::from_secs(UPDATE_INSTALL_LOCK_SECS));
            }
            return UpdateInstallGuard::allow();
        }
        let guard = crate::update_guard::evaluate_update_install_guard(
            inner.active.is_some(),
            inner.queue.len(),
            &schedules,
            now,
        );
        if guard.allowed && lock {
            inner.update_install_until =
                Some(Instant::now() + Duration::from_secs(UPDATE_INSTALL_LOCK_SECS));
            tracing::info!("Update install lock acquired");
        }
        guard
    }

    /// Release the update install lock (for example when the installer
    /// process could not be spawned). Safe to call when no lock is held.
    pub fn cancel_update_install(&self) {
        let mut inner = self.inner.lock().unwrap();
        if inner.update_install_until.take().is_some() {
            tracing::info!("Update install lock released");
        }
    }

    /// Validate and enqueue a generation job. Returns the queued job.
    pub fn enqueue_job(&self, mut params: GenerationParams, priority: i32) -> Result<Job, String> {
        params.validate()?;
        if self.inner.lock().unwrap().update_install_locked() {
            return Err("The application is being updated; generation is temporarily unavailable".into());
        }
        let settings = self.settings_snapshot();
        let model = self
            .resolve_model(&settings, Some(&params.model_id))
            .ok_or_else(|| "No image model is available. Import a model on the Models / Settings page first.".to_string())?;
        params.model_id = model.id.clone();
        if params.prompt.trim().is_empty() {
            params.prompt = settings.prompt.clone();
        }
        if params.use_model_loras {
            // Merge the LoRAs inherited by the resolved model in front of the
            // explicit list; an explicit entry for the same adapter wins
            // (keeps its position from the model binding).
            let mut merged: Vec<LoraRef> = model
                .loras
                .iter()
                .filter(|l| !l.lora_id.trim().is_empty())
                .cloned()
                .collect();
            for l in &params.loras {
                let id = l.lora_id.trim();
                let same = if id.is_empty() {
                    None
                } else {
                    merged.iter().position(|m| m.lora_id == id)
                };
                match same {
                    Some(pos) => merged[pos] = l.clone(),
                    None => {
                        let dup_path = !l.path.trim().is_empty()
                            && merged.iter().any(|m| !m.path.trim().is_empty() && m.path == l.path);
                        if !dup_path {
                            merged.push(l.clone());
                        }
                    }
                }
            }
            if merged.len() > 16 {
                return Err(
                    "At most 16 LoRA adapters can be attached to one generation (the model inherits several LoRAs on top of the selected ones)".into(),
                );
            }
            params.loras = merged;
            // The stored job keeps the fully resolved explicit list, so retries
            // reproduce the same adapters even if model bindings change later.
            params.use_model_loras = false;
        }
        params.loras = self.resolve_loras(&params.loras)?;
        // An explicit per-job VAE file must exist before the job is queued.
        // `Some("")` intentionally selects the model's built-in VAE (ignoring
        // the global setting) and `None` follows the global setting; neither
        // needs a file check here.
        if let Some(vae) = params.vae_path.as_deref() {
            let vae = vae.trim();
            if !vae.is_empty() && !Path::new(vae).is_file() {
                return Err(format!("VAE file not found: {vae}"));
            }
        }
        if params.fit_to_desktop && (params.target_width < 64 || params.target_height < 64) {
            let Some((w, h)) = self.desktop_target_size() else {
                return Err(
                    "Desktop fit was requested but the desktop resolution is unknown (no monitor has reported its size yet)".into(),
                );
            };
            params.target_width = w.max(64);
            params.target_height = h.max(64);
        }
        let (mut backend_key, engine_dir) = self.resolve_backend(&settings, params.backend.as_deref());
        if !engine_dir.join("stable-diffusion.dll").is_file() {
            return Err(format!(
                "The selected {backend_key} inference engine is not installed (missing {})",
                engine_dir.join("stable-diffusion.dll").display()
            ));
        }
        let presence = self.presence();
        // Memory feasibility (always enforced, independent of quiet mode and
        // presence boost): a GPU job that cannot fit in VRAM or host RAM is
        // switched to the installed CPU engine when that is viable; otherwise
        // the job is refused with the measured reasons.
        let (_total_ram_mb, avail_ram_mb) = sysinfo::quick_memory_mb();
        // A pre-flight GPU fallback only describes which backend the job will
        // most likely use when it starts; it must never rewrite the stored
        // params. The runner re-evaluates memory for the actual attempt
        // (attempt-local override), so retries/history keep the original
        // backend/device selection and a later retry can use the GPU again.
        let mut fell_back_to_cpu = false;
        match self.memory_decision(
            &settings,
            &params,
            model.size_bytes,
            &backend_key,
            &engine_dir,
            &presence,
            avail_ram_mb,
        ) {
            MemoryDecision::Run => {}
            MemoryDecision::FallbackToCpu(reason) => {
                let cpu_dir = self.app_home.join("engines").join("cpu");
                let cpu_dll = cpu_dir.join("stable-diffusion.dll");
                if !cpu_dll.is_file() {
                    return Err(format!(
                        "Not enough memory to start generation: GPU backend '{backend_key}' cannot run ({reason}); CPU fallback is also unavailable (the CPU inference engine is not installed: {} is missing).",
                        cpu_dll.display()
                    ));
                }
                tracing::warn!(
                    "Job for model '{}' on {}x{}: {reason}; the attempt will fall back to the CPU backend",
                    model.file_name,
                    params.width,
                    params.height
                );
                fell_back_to_cpu = true;
                backend_key = "cpu".to_string();
            }
            MemoryDecision::Refuse(reason) => return Err(reason),
        }
        // Reject unknown device selections early instead of failing inside the worker.
        // On a CPU fallback the job's original GPU device request is irrelevant.
        let device_request = if fell_back_to_cpu {
            None
        } else {
            params.device.as_deref()
        };
        let _ = self.resolve_device(&settings, device_request, &backend_key)?;
        let quiet = (params.quiet || settings.quiet_mode) && !presence.boost;
        if quiet && settings.quiet_memory_limit_mb > 0 {
            let on_gpu = backend_key != "cpu";
            let estimate = params.estimated_runtime_memory_mb(on_gpu);
            let budget = settings.quiet_memory_limit_mb as u64;
            if estimate > budget {
                return Err(format!(
                    "Quiet generation refused: the estimated working memory (~{estimate} MB for {}x{} on {}) exceeds the quiet memory budget of {budget} MB. Increase the budget in Settings, lower the resolution, or run the job without quiet mode.",
                    params.width, params.height, backend_key
                ));
            }
        }
        let job = Job {
            id: new_id(),
            status: JobStatus::Queued,
            priority,
            params,
            created_at: now_rfc3339(),
            started_at: None,
            finished_at: None,
            error: None,
            image_path: None,
            history_id: None,
            attempts: 0,
            stage: "queued".into(),
            progress_step: 0,
            progress_total: 0,
            elapsed_ms: 0,
            worker_pid: None,
            wait_reasons: Vec::new(),
            stage_before_pause: String::new(),
            resume_override: false,
        };
        {
            let mut inner = self.inner.lock().unwrap();
            // Re-check under the lock: UPDATE_INSTALL_GUARD may have acquired
            // the install lock after the early check above.
            if inner.update_install_locked() {
                return Err("The application is being updated; generation is temporarily unavailable".into());
            }
            let owner = inner.owner_session;
            let owner_user = if inner.owner_user.is_empty() {
                None
            } else {
                Some(inner.owner_user.clone())
            };
            inner.job_owner_session.insert(job.id.clone(), owner);
            inner.job_owner_user.insert(job.id.clone(), owner_user);
            inner.queue.push(job.clone());
            inner.queue.sort_by(|a, b| {
                b.priority
                    .cmp(&a.priority)
                    .then_with(|| a.created_at.cmp(&b.created_at))
            });
            let _ = self.db.upsert_job(&job);
        }
        let _ = self.job_tx.send(JobCommand::Run);
        Ok(job)
    }

    /// Take the next queued job and mark it as the active job.
    pub fn take_next_job(&self) -> Option<Job> {
        let mut inner = self.inner.lock().unwrap();
        if inner.queue.is_empty() {
            return None;
        }
        let mut job = inner.queue.remove(0);
        job.status = JobStatus::Running;
        // (background jobs are already cancelled on sign-out by sync_owner)
        job.started_at = Some(now_rfc3339());
        job.stage = "starting".into();
        job.attempts += 1;
        let _ = self.db.upsert_job(&job);
        inner.active = Some(job.clone());
        Some(job)
    }

    pub fn cancel_job(&self, job_id: &str) -> bool {
        if job_id.is_empty() {
            return false;
        }
        let mut inner = self.inner.lock().unwrap();
        if let Some(pos) = inner.queue.iter().position(|j| j.id == job_id) {
            let mut job = inner.queue.remove(pos);
            job.status = JobStatus::Cancelled;
            job.finished_at = Some(now_rfc3339());
            job.error = Some("Cancelled before start".into());
            job.stage = "cancelled".into();
            let _ = self.db.upsert_job(&job);
            if let Some(last) = inner.last_completed.as_mut() {
                let _ = last;
            }
            drop(inner);
            let _ = self.job_tx.send(JobCommand::Cancel {
                job_id: job_id.to_string(),
            });
            return true;
        }
        let active_match = inner
            .active
            .as_ref()
            .map(|j| j.id == job_id || job_id.is_empty())
            .unwrap_or(false);
        drop(inner);
        if active_match {
            let _ = self.job_tx.send(JobCommand::Cancel {
                job_id: job_id.to_string(),
            });
            return true;
        }
        false
    }

    /// User clicked "Continue anyway" on a paused background job. Persists the
    /// per-job override so non-resource waiting conditions no longer pause it
    /// again, clears the displayed wait reasons and resumes the worker. Hard
    /// resource safety (critical free RAM) is still enforced: when the PC is
    /// critically low on memory the request is refused with the concrete
    /// reason and the job stays paused with its progress preserved.
    pub fn continue_job(&self, job_id: &str) -> Result<(), (&'static str, String)> {
        let active_id = {
            let inner = self.inner.lock().unwrap();
            match inner.active.as_ref() {
                Some(a) if job_id.is_empty() || a.id == job_id => Some((a.id.clone(), a.stage.clone())),
                _ => None,
            }
        };
        let Some((active_id, stage)) = active_id else {
            return Err(("not_found", "No paused job matches this id".into()));
        };
        if stage != "paused" {
            return Err(("conflict", "The job is not paused".into()));
        }
        let settings = self.settings_snapshot();
        let (_, avail_ram_mb) = sysinfo::quick_memory_mb();
        if let Some(reason) = paused_job_continue_refusal(
            avail_ram_mb,
            settings.preempt_min_free_ram_mb,
            settings.preempt_critical_free_ram_mb,
        ) {
            return Err(("resource", reason));
        }
        let snapshot = {
            let mut inner = self.inner.lock().unwrap();
            match inner.active.as_mut() {
                Some(a) if a.id == active_id && a.stage == "paused" => {
                    a.resume_override = true;
                    a.wait_reasons.clear();
                    Some(a.clone())
                }
                _ => None,
            }
        };
        let Some(snapshot) = snapshot else {
            return Err(("conflict", "The job is no longer paused".into()));
        };
        let _ = self.db.upsert_job(&snapshot);
        tracing::info!(
            "Continue anyway requested for paused job {} (override persisted)",
            active_id
        );
        let _ = self.job_tx.send(JobCommand::Resume {
            job_id: active_id,
        });
        Ok(())
    }

    pub fn queue_status(&self, limit: u32) -> (Option<Job>, Vec<Job>) {
        let inner = self.inner.lock().unwrap();
        let active = inner.active.clone();
        let queued: Vec<Job> = inner.queue.iter().take(limit as usize).cloned().collect();
        (active, queued)
    }

    /// Recent jobs from the database with live progress merged from memory.
    pub fn list_jobs(&self, limit: u32) -> Vec<Job> {
        let db_jobs = self.db.list_recent_jobs(limit.clamp(1, 500));
        let inner = self.inner.lock().unwrap();
        db_jobs
            .into_iter()
            .map(|mut j| {
                if let Some(a) = inner.active.as_ref() {
                    if a.id == j.id {
                        return a.clone();
                    }
                }
                if let Some(q) = inner.queue.iter().find(|q| q.id == j.id) {
                    return q.clone();
                }
                if let Some(l) = inner.last_completed.as_ref() {
                    if l.id == j.id {
                        return l.clone();
                    }
                }
                j.progress_step = 0;
                j
            })
            .collect()
    }

    pub fn last_completed_clone(&self) -> Option<Job> {
        self.inner.lock().unwrap().last_completed.clone()
    }

    pub fn status(&self) -> ServiceStatus {
        let settings = self.settings_snapshot();
        let presence = self.presence();
        let inner = self.inner.lock().unwrap();
        ServiceStatus {
            active_user: presence.active_user.clone(),
            active_session: presence.session_id,
            session_locked: presence.locked,
            full_power_background: presence.boost,
            presence_detail: presence.detail.clone(),
            version: VERSION.to_string(),
            uptime_secs: self.started.elapsed().as_secs(),
            worker: inner.worker.clone(),
            active_job: inner.active.clone(),
            queued_jobs: inner.queue.clone(),
            scheduler_paused: inner.scheduler_paused,
            wallpaper: inner.wallpaper.clone(),
            last_completed_job: inner.last_completed.clone(),
            device_summary: inner.device_summary.clone(),
            model_summary: inner.model_summary.clone(),
            schedule_waits: inner.schedule_waits.values().cloned().collect(),
            service_host: format!(
                "{} (pid {})",
                std::env::var("COMPUTERNAME").unwrap_or_else(|_| "local".into()),
                std::process::id()
            ),
            agent_online: inner.agent_online(),
        }
        .with_settings_hint(&settings)
    }

    // ---------------- wallpaper actions ----------------

    pub fn push_action(&self, kind: WallpaperActionKind) -> WallpaperAction {
        let action = WallpaperAction {
            id: new_id(),
            kind,
            created_at: now_rfc3339(),
        };
        let mut inner = self.inner.lock().unwrap();
        inner.pending_actions.push_back(action.clone());
        while inner.pending_actions.len() > 32 {
            inner.pending_actions.pop_front();
        }
        inner.wallpaper.pending = true;
        action
    }

    /// Called when the agent polls: returns actions to execute and stores the ack.
    pub fn agent_take_actions(&self, poll: &AgentPoll) -> Vec<WallpaperAction> {
        let mut inner = self.inner.lock().unwrap();
        let now = Instant::now();
        inner.agent_last_seen = Some(now);
        {
            let a = inner.agents.entry(poll.session_id).or_default();
            if !poll.user.is_empty() {
                a.user = poll.user.clone();
            }
            a.last_seen = Some(now);
            a.idle_secs = poll.idle_secs;
            a.locked = poll.session_locked;
        }
        // A poll from a new interactive session is processed immediately so
        // user switches cancel the previous user's background work without
        // waiting for the periodic loop.
        let _ = self.sync_owner_locked(&mut inner);
        if !poll.monitors.is_empty() && inner.owner_session == Some(poll.session_id) {
            inner.monitors = poll.monitors.clone();
        }
        if let Some(ack) = &poll.ack {
            apply_agent_ack(&mut inner, ack);
        }
        for ack in &poll.acks {
            apply_agent_ack(&mut inner, ack);
        }
        // Only the agent of the current interactive user receives wallpaper
        // actions; background/disconnected sessions never touch the desktop.
        if inner.owner_session.is_some() && inner.owner_session != Some(poll.session_id) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for _ in 0..8 {
            match inner.pending_actions.pop_front() {
                Some(a) => {
                    inner.inflight.insert(a.id.clone(), a.clone());
                    out.push(a);
                }
                None => break,
            }
        }
        inner.wallpaper.pending = !inner.pending_actions.is_empty();
        if inner.agent_last_seen.is_some() {
            inner.wallpaper.agent_last_seen = Some(now_rfc3339());
        }
        if inner.inflight.len() > 64 {
            // Drop stale inflight entries (agent never acked them).
            let keep: Vec<String> = inner.inflight.keys().take(32).cloned().collect();
            inner.inflight.retain(|k, _| keep.contains(k));
        }
        out
    }

    pub fn emit_notify(&self) {
        let inner = self.inner.lock().unwrap();
        if inner.wallpaper.pending {
            return;
        }
        drop(inner);
        self.push_action(WallpaperActionKind::Notify {
            title: "Wallpaper AI".into(),
            body: "New wallpaper generated".into(),
            image_path: None,
            undo_label: None,
            apply_label: None,
            apply_job_id: None,
        });
    }

    /// Job the per-user agent should describe in its live notification, if
    /// desktop notifications are enabled. Prefers the active quiet/background
    /// job, otherwise the first queued one; manual foreground jobs are ignored.
    pub fn notification_job(&self) -> Option<Job> {
        if !self.settings_snapshot().notifications_enabled {
            return None;
        }
        let inner = self.inner.lock().unwrap();
        pick_notification_job(inner.active.as_ref(), &inner.queue)
    }
}

/// Hard resource safety guard shared by automatic preemption and the manual
/// "Continue anyway" action: a critical free-RAM shortage must never be
/// bypassed by a user override. Returns the concrete reason when the guard
/// trips. A threshold of 0 disables the check.
pub(crate) fn critical_ram_reason(avail_ram_mb: u64, critical_free_ram_mb: u64) -> Option<String> {
    if critical_free_ram_mb > 0 && avail_ram_mb < critical_free_ram_mb {
        Some(format!(
            "critical free RAM: {avail_ram_mb} MB available, below the {critical_free_ram_mb} MB critical threshold"
        ))
    } else {
        None
    }
}

/// Refusal returned when "Continue anyway" cannot safely resume a paused job.
/// Non-resource waiting conditions are bypassed by the override, but PC memory
/// resource limits still apply: the hard critical free-RAM guard and the
/// configurable soft free-RAM threshold (0 disables it) each refuse with a
/// concrete explanation.
pub(crate) fn paused_job_continue_refusal(
    avail_ram_mb: u64,
    preempt_min_free_ram_mb: u64,
    critical_free_ram_mb: u64,
) -> Option<String> {
    if let Some(reason) = critical_ram_reason(avail_ram_mb, critical_free_ram_mb) {
        return Some(format!(
            "Cannot continue the paused job: {reason}. Close memory-heavy applications and try again."
        ));
    }
    if preempt_min_free_ram_mb > 0 && avail_ram_mb < preempt_min_free_ram_mb {
        return Some(format!(
            "Cannot continue the paused job: free RAM {avail_ram_mb} MB is below the {preempt_min_free_ram_mb} MB limit. Close memory-heavy applications and try again."
        ));
    }
    None
}

/// Safety reserves (MiB) used by the pre-flight memory checks.
pub const RAM_MARGIN_MB: u64 = 256;
pub const VRAM_MARGIN_MB: u64 = 256;
const MIB: u64 = 1024 * 1024;
/// A GPU attempt must be able to keep at least this fraction of the model
/// weights resident in VRAM (1/4 = at least 25%). The rest may be offloaded to
/// host RAM by the engine's `auto_fit` planner; requiring a meaningful resident
/// share keeps a GPU attempt worthwhile and bounds pathological offload.
pub const GPU_MIN_RESIDENT_WEIGHT_DIVISOR: u64 = 4;

/// Effective device request for a resolved backend: an explicit per-job device
/// wins, then the global setting. The CPU engine has no selectable GPU device,
/// so for the CPU backend the global (GPU) device preference is ignored; an
/// explicit per-job device is still honoured/validated.
pub fn effective_device_request<'a>(
    backend_key: &str,
    params_device: Option<&'a str>,
    settings_device: &'a str,
) -> &'a str {
    let explicit = params_device.map(str::trim).filter(|s| !s.is_empty());
    if backend_key.eq_ignore_ascii_case("cpu") {
        return explicit.unwrap_or("");
    }
    explicit.unwrap_or_else(|| settings_device.trim())
}

/// Find the device matching `want` (id or name, case-insensitive) among the
/// devices that actually belong to `backend_key`. A GPU engine build also
/// lists the CPU device; that entry must never satisfy a GPU device request.
pub fn match_backend_device<'a>(
    devices: &'a [DeviceInfo],
    backend_key: &str,
    want: &str,
) -> Result<&'a DeviceInfo, String> {
    let backend_devices: Vec<&DeviceInfo> = devices
        .iter()
        .filter(|d| d.backend.eq_ignore_ascii_case(backend_key))
        .collect();
    if let Some(d) = backend_devices
        .iter()
        .copied()
        .find(|d| d.id.eq_ignore_ascii_case(want) || d.name.eq_ignore_ascii_case(want))
    {
        return Ok(d);
    }
    let available: Vec<String> = backend_devices.iter().map(|d| d.id.clone()).collect();
    let other_backends: Vec<String> = devices
        .iter()
        .filter(|d| !d.backend.eq_ignore_ascii_case(backend_key))
        .map(|d| format!("{} [{}]", d.name, d.backend))
        .collect();
    let mut msg = format!(
        "The device '{want}' is not available for the {backend_key} backend (available: {})",
        if available.is_empty() {
            "none".to_string()
        } else {
            available.join(", ")
        }
    );
    if !other_backends.is_empty() {
        msg.push_str(&format!(
            "; devices of other backends cannot be used: {}",
            other_backends.join(", ")
        ));
    }
    Err(msg)
}

/// Free VRAM (MiB) required for a GPU attempt.
///
/// The engine always runs with `auto_fit` and `max_vram`: weights that exceed
/// the available VRAM budget are offloaded to host RAM, and large outputs use
/// tiled VAE decode. The real VRAM floor is therefore the GPU working set
/// (activations + runtime/context overhead), a safety reserve, and a minimum
/// resident share of the model weights (25%). The remaining weights may live
/// in host RAM, which [`gpu_required_host_ram_mb`] checks separately.
pub fn gpu_required_vram_mb(params: &GenerationParams, model_size_bytes: u64) -> u64 {
    let weights_mb = model_size_bytes / MIB;
    let min_resident_weights_mb = weights_mb / GPU_MIN_RESIDENT_WEIGHT_DIVISOR;
    params.estimated_runtime_memory_mb(true) + min_resident_weights_mb + VRAM_MARGIN_MB
}

/// Free VRAM (MiB) available for model weights on a GPU attempt after keeping
/// the estimated working set and the safety reserve free. This is also the
/// `max_vram` weight budget sent to the engine, so weights beyond it are
/// offloaded to host RAM instead of causing a GPU allocation failure.
pub fn gpu_resident_weight_budget_mb(params: &GenerationParams, free_vram_mb: u64) -> u64 {
    free_vram_mb.saturating_sub(params.estimated_runtime_memory_mb(true) + VRAM_MARGIN_MB)
}

/// Model weights (MiB) that must be offloaded to host RAM on a GPU attempt
/// whose VRAM weight budget is `resident_weight_budget_mb`.
pub fn gpu_offloaded_weights_mb(model_size_bytes: u64, resident_weight_budget_mb: u64) -> u64 {
    (model_size_bytes / MIB).saturating_sub(resident_weight_budget_mb)
}

/// Host RAM (MiB) required for a GPU attempt: GPU working memory/staging +
/// model weights that do not fit in the VRAM weight budget + safety reserve.
pub fn gpu_required_host_ram_mb(
    params: &GenerationParams,
    model_size_bytes: u64,
    resident_weight_budget_mb: u64,
) -> u64 {
    params.estimated_runtime_memory_mb(true)
        + gpu_offloaded_weights_mb(model_size_bytes, resident_weight_budget_mb)
        + RAM_MARGIN_MB
}

/// Host RAM (MiB) required for a CPU attempt: model weights + CPU working
/// memory estimate + safety reserve.
pub fn cpu_required_ram_mb(params: &GenerationParams, model_size_bytes: u64) -> u64 {
    params.estimated_total_memory_mb(model_size_bytes, false) + RAM_MARGIN_MB
}

/// GPU feasibility check.
///
/// The GPU attempt is viable only when a device of `backend_key` is found
/// (matching `requested_device` by id/name, or the first such device with
/// known memory when empty), its memory is known (`total_bytes > 0`), it
/// reports at least [`gpu_required_vram_mb`] free VRAM, and the host has
/// enough free RAM for the GPU working set plus any model weights that must be
/// offloaded to host RAM (with a known, non-zero RAM value). Unknown memory,
/// empty device lists and devices of other backends are never treated as
/// viable. Returns the validated device.
pub fn evaluate_gpu_memory(
    devices: &[DeviceInfo],
    backend_key: &str,
    requested_device: &str,
    params: &GenerationParams,
    model_size_bytes: u64,
    avail_ram_mb: u64,
) -> Result<DeviceInfo, String> {
    let backend_devices: Vec<&DeviceInfo> = devices
        .iter()
        .filter(|d| d.backend.eq_ignore_ascii_case(backend_key))
        .collect();
    if backend_devices.is_empty() {
        let seen = if devices.is_empty() {
            "no devices".to_string()
        } else {
            devices
                .iter()
                .map(|d| format!("{} [{}]", d.name, d.backend))
                .collect::<Vec<_>>()
                .join(", ")
        };
        return Err(format!(
            "no {backend_key} GPU device is available (the engine exposes: {seen})"
        ));
    }
    let want = requested_device.trim();
    let dev = if want.is_empty() {
        match backend_devices.iter().copied().find(|d| d.total_bytes > 0) {
            Some(d) => d,
            None => {
                return Err(format!(
                    "the {backend_key} GPU device(s) do not report their memory size (VRAM unknown): {}",
                    backend_devices
                        .iter()
                        .map(|d| d.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
        }
    } else {
        match backend_devices
            .iter()
            .copied()
            .find(|d| d.id.eq_ignore_ascii_case(want) || d.name.eq_ignore_ascii_case(want))
        {
            Some(d) if d.total_bytes > 0 => d,
            Some(d) => {
                return Err(format!(
                    "the {backend_key} GPU device '{}' does not report its memory size (VRAM unknown)",
                    d.name
                ));
            }
            None => {
                let available: Vec<String> = backend_devices.iter().map(|d| d.id.clone()).collect();
                return Err(format!(
                    "the requested {backend_key} device '{want}' is not available (available: {})",
                    available.join(", ")
                ));
            }
        }
    };
    let free_mb = dev.free_bytes / MIB;
    let total_mb = dev.total_bytes / MIB;
    let required_vram_mb = gpu_required_vram_mb(params, model_size_bytes);
    if dev.free_bytes == 0 || free_mb < required_vram_mb {
        return Err(format!(
            "{backend_key} device '{}' has {free_mb} MB free VRAM of {total_mb} MB, but {required_vram_mb} MB is required (GPU working memory + minimum resident model weights + {VRAM_MARGIN_MB} MB reserve; the engine offloads the rest with auto_fit)",
            dev.name
        ));
    }
    let weight_budget_mb = gpu_resident_weight_budget_mb(params, free_mb);
    let required_host_ram_mb =
        gpu_required_host_ram_mb(params, model_size_bytes, weight_budget_mb);
    if avail_ram_mb == 0 {
        return Err(format!(
            "available host RAM could not be determined (the GPU attempt requires at least {required_host_ram_mb} MB of RAM including a {RAM_MARGIN_MB} MB reserve)"
        ));
    }
    if avail_ram_mb < required_host_ram_mb {
        return Err(format!(
            "only {avail_ram_mb} MB free host RAM is available, but {required_host_ram_mb} MB is required for the GPU attempt (offloaded model weights + working memory + {RAM_MARGIN_MB} MB reserve)"
        ));
    }
    Ok(dev.clone())
}

/// Strict CPU feasibility check: the CPU engine must be installed and the host
/// must report enough free RAM for the full CPU estimate plus the reserve.
pub fn evaluate_cpu_memory(
    cpu_engine_installed: bool,
    required_ram_mb: u64,
    avail_ram_mb: u64,
) -> Result<(), String> {
    if !cpu_engine_installed {
        return Err(
            "the CPU inference engine is not installed (engines/cpu/stable-diffusion.dll is missing)"
                .to_string(),
        );
    }
    if avail_ram_mb == 0 {
        return Err(format!(
            "available host RAM could not be determined (the CPU backend requires about {required_ram_mb} MB including a {RAM_MARGIN_MB} MB reserve)"
        ));
    }
    if avail_ram_mb < required_ram_mb {
        return Err(format!(
            "only {avail_ram_mb} MB free RAM is available, but about {required_ram_mb} MB is required on the CPU backend (model weights + working memory + {RAM_MARGIN_MB} MB reserve)"
        ));
    }
    Ok(())
}

/// Result of the memory feasibility decision for a job whose backend has
/// already been resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MemoryDecision {
    /// The resolved backend can run this job.
    Run,
    /// The resolved GPU backend is not viable, but the CPU fallback is; the
    /// payload explains why the GPU attempt was rejected.
    FallbackToCpu(String),
    /// Neither the resolved backend nor the CPU fallback can run the job; the
    /// payload is the user-facing reason.
    Refuse(String),
}

/// Pure memory-feasibility decision.
///
/// * `resolved_backend`: backend key picked by `resolve_backend`.
/// * `gpu_devices`: fresh probe result for the resolved GPU backend (`None`
///   when the resolved backend is CPU).
/// * `requested_device`: effective device request (empty = automatic).
/// * `avail_ram_mb`: free host RAM in MiB (`0` = unknown, never viable).
/// * `cpu_engine_installed`: whether the CPU engine DLL exists.
pub fn decide_memory(
    resolved_backend: &str,
    params: &GenerationParams,
    model_size_bytes: u64,
    gpu_devices: Option<&Result<Vec<DeviceInfo>, String>>,
    requested_device: &str,
    avail_ram_mb: u64,
    cpu_engine_installed: bool,
) -> MemoryDecision {
    if resolved_backend.eq_ignore_ascii_case("cpu") {
        let need = cpu_required_ram_mb(params, model_size_bytes);
        return match evaluate_cpu_memory(cpu_engine_installed, need, avail_ram_mb) {
            Ok(()) => MemoryDecision::Run,
            Err(cpu_reason) => MemoryDecision::Refuse(format!(
                "Not enough memory to start generation on the CPU backend: {cpu_reason}. Close memory-heavy applications or lower the resolution."
            )),
        };
    }
    let gpu_result: Result<DeviceInfo, String> = match gpu_devices {
        None => Err("GPU devices were not queried".to_string()),
        Some(Err(e)) => Err(format!("GPU device probe failed: {e}")),
        Some(Ok(devices)) => evaluate_gpu_memory(
            devices,
            resolved_backend,
            requested_device,
            params,
            model_size_bytes,
            avail_ram_mb,
        ),
    };
    match gpu_result {
        Ok(_) => MemoryDecision::Run,
        Err(gpu_reason) => {
            let cpu_need = cpu_required_ram_mb(params, model_size_bytes);
            match evaluate_cpu_memory(cpu_engine_installed, cpu_need, avail_ram_mb) {
                Ok(()) => MemoryDecision::FallbackToCpu(gpu_reason),
                Err(cpu_reason) => MemoryDecision::Refuse(format!(
                    "Not enough memory to start generation: GPU backend '{resolved_backend}' cannot run ({gpu_reason}); CPU fallback is also unavailable ({cpu_reason}). Close memory-heavy applications, lower the resolution, or install the CPU engine."
                )),
            }
        }
    }
}

/// Store the result of one executed wallpaper action. Unknown/duplicate action
/// ids (already timed out or acked) are ignored.
fn apply_agent_ack(inner: &mut Inner, ack: &AgentAck) {
    let Some(action) = inner.inflight.remove(&ack.action_id) else {
        return;
    };
    match &action.kind {
        WallpaperActionKind::Apply { path, .. } => {
            if ack.ok {
                inner.wallpaper.last_applied_path = Some(path.clone());
                inner.wallpaper.last_applied_at = Some(now_rfc3339());
                inner.wallpaper.last_error = None;
                if !ack.previous_paths.is_empty() {
                    inner.previous_wallpapers = ack.previous_paths.clone();
                }
                if ack.previous_fit.is_some() {
                    inner.previous_fit = ack.previous_fit.clone();
                }
            } else {
                inner.wallpaper.last_error = Some(ack.error.clone());
            }
        }
        WallpaperActionKind::ApplyLockScreen { path } => {
            if ack.ok {
                inner.wallpaper.last_error = None;
                tracing::info!("Lock screen wallpaper applied: {path}");
            } else {
                inner.wallpaper.last_error = Some(ack.error.clone());
            }
        }
        WallpaperActionKind::Restore { .. } => {
            if ack.ok {
                inner.wallpaper.last_error = None;
            } else {
                inner.wallpaper.last_error = Some(ack.error.clone());
            }
        }
        WallpaperActionKind::Notify { .. } => {}
    }
}

/// Pick the quiet/background job shown in the agent's progress notification.
fn pick_notification_job(active: Option<&Job>, queued: &[Job]) -> Option<Job> {
    if let Some(a) = active {
        if a.params.is_background() {
            return Some(a.clone());
        }
    }
    queued
        .iter()
        .find(|j| j.params.is_background())
        .cloned()
}

/// Small helper trait so `status()` can attach the resolved scheduler hint
/// without exposing settings fields in the public status type.
trait WithSettingsHint {
    fn with_settings_hint(self, settings: &Settings) -> ServiceStatus;
}

impl WithSettingsHint for ServiceStatus {
    fn with_settings_hint(mut self, settings: &Settings) -> ServiceStatus {
        if self.device_summary.is_empty() {
            self.device_summary = format!("{} backend", settings.backend);
        }
        self
    }
}

/// Engine preference order for a requested backend.
///
/// `auto` (and any unknown value) prefers the GPU builds; an explicit `cuda`
/// request falls back to Vulkan and then CPU when no usable CUDA engine is
/// installed (missing, or present but unable to expose a CUDA device as in a
/// Hyper-V GPU-PV guest). `vulkan` and `cpu` stay strict: a missing explicitly
/// selected engine is reported to the caller instead of silently running
/// somewhere else.
fn backend_candidates(want: &str) -> Vec<&'static str> {
    match want {
        "cpu" => vec!["cpu"],
        "vulkan" => vec!["vulkan"],
        "cuda" => vec!["cuda", "vulkan", "cpu"],
        _ => vec!["cuda", "vulkan", "cpu"],
    }
}

/// First candidate whose engine is installed and usable. A `cuda` candidate is
/// only accepted when `cuda_usable("cuda")` is true, so an installed CUDA
/// engine without a visible CUDA device is skipped like a missing one.
fn pick_backend(
    keys: &[&'static str],
    installed: &dyn Fn(&str) -> bool,
    cuda_usable: &dyn Fn(&str) -> bool,
) -> Option<&'static str> {
    keys.iter().copied().find(|k| {
        if !installed(k) {
            return false;
        }
        *k != "cuda" || cuda_usable(k)
    })
}

#[cfg(test)]
mod tests {
    use super::{
        apply_agent_ack, backend_candidates, cpu_required_ram_mb, decide_memory,
        effective_device_request, evaluate_cpu_memory, evaluate_gpu_memory,
        gpu_offloaded_weights_mb, gpu_required_host_ram_mb, gpu_required_vram_mb,
        gpu_resident_weight_budget_mb, match_backend_device, paused_job_continue_refusal,
        pick_backend, pick_notification_job, DeviceInfo, Inner, MemoryDecision,
        GPU_MIN_RESIDENT_WEIGHT_DIVISOR, RAM_MARGIN_MB, VRAM_MARGIN_MB,
    };
    use std::collections::BTreeMap;
    use wallpaper_core::*;

    fn dev(name: &str, backend: &str, free_mb: u64, total_mb: u64) -> DeviceInfo {
        DeviceInfo {
            id: name.to_ascii_lowercase(),
            name: name.to_string(),
            description: String::new(),
            backend: backend.to_string(),
            free_bytes: free_mb * 1024 * 1024,
            total_bytes: total_mb * 1024 * 1024,
            available: true,
            unavailable_reason: String::new(),
        }
    }

    fn params_at(width: u32, height: u32) -> GenerationParams {
        let mut p = GenerationParams::default();
        p.width = width;
        p.height = height;
        p
    }

    /// 2 GiB model -> 2048 MiB of weights.
    const MODEL_2G: u64 = 2048 * 1024 * 1024;

    fn test_job(id: &str, source: &str, quiet: bool) -> Job {
        let mut params = GenerationParams::default();
        params.source = source.into();
        params.quiet = quiet;
        Job {
            id: id.into(),
            status: JobStatus::Running,
            priority: 0,
            params,
            created_at: String::new(),
            started_at: None,
            finished_at: None,
            error: None,
            image_path: None,
            history_id: None,
            attempts: 0,
            stage: "sampling".into(),
            progress_step: 3,
            progress_total: 20,
            elapsed_ms: 1200,
            worker_pid: None,
            wait_reasons: Vec::new(),
            stage_before_pause: String::new(),
            resume_override: false,
        }
    }

    #[test]
    fn continue_anyway_refuses_below_soft_or_critical_free_ram() {
        // Plenty of RAM: the user override is allowed.
        assert!(paused_job_continue_refusal(2048, 1024, 512).is_none());
        // Soft threshold (0 = disabled) also protects resources.
        assert!(paused_job_continue_refusal(800, 1024, 512).is_some());
        assert!(paused_job_continue_refusal(800, 0, 512).is_none());
        // Below the hard critical threshold: critical refusal wins.
        let reason = paused_job_continue_refusal(256, 1024, 512).expect("critical RAM must refuse");
        assert!(reason.contains("256 MB"), "reason should include available RAM: {reason}");
        assert!(reason.contains("512 MB"), "reason should include threshold: {reason}");
        assert!(reason.contains("critical free RAM"), "reason should name the guard: {reason}");
        // Soft limit refusal names available RAM and the configured limit.
        let soft = paused_job_continue_refusal(800, 1024, 512).expect("soft RAM must refuse");
        assert!(soft.contains("800 MB"), "reason should include available RAM: {soft}");
        assert!(soft.contains("1024 MB"), "reason should include limit: {soft}");
        // Unknown free RAM (0) is never allowed while either guard is enabled.
        assert!(paused_job_continue_refusal(0, 1024, 512).is_some());
        // Thresholds of 0 disable the guards.
        assert!(paused_job_continue_refusal(10, 0, 0).is_none());
    }

    #[test]
    fn notification_job_prefers_active_background_and_skips_manual_foreground() {
        let quiet_active = test_job("q1", "manual", true);
        let manual_active = test_job("m1", "manual", false);
        let tray_queued = test_job("t1", "tray", false);
        let quiet_queued = test_job("q2", "tray", true);

        assert_eq!(
            pick_notification_job(Some(&quiet_active), &[]).map(|j| j.id),
            Some("q1".into())
        );
        assert_eq!(
            pick_notification_job(Some(&manual_active), &[]).map(|j| j.id),
            None
        );
        // A quiet/background job queued behind foreground work still gets a
        // notification (its Cancel removes the queued job).
        assert_eq!(
            pick_notification_job(Some(&manual_active), &[tray_queued.clone(), quiet_queued.clone()])
                .map(|j| j.id),
            Some("t1".into())
        );
        assert_eq!(
            pick_notification_job(None, &[test_job("m2", "manual", false), quiet_queued.clone()])
                .map(|j| j.id),
            Some("q2".into())
        );
        assert_eq!(
            pick_notification_job(None, &[test_job("m2", "manual", false)]).map(|j| j.id),
            None
        );
    }

    #[test]
    fn apply_agent_ack_records_previous_wallpaper_and_ignores_duplicates() {
        let mut inner = Inner::default();
        let action = WallpaperAction {
            id: "a1".into(),
            kind: WallpaperActionKind::Apply {
                path: r"C:\Pictures\new.png".into(),
                monitor_id: String::new(),
                fit: "fill".into(),
            },
            created_at: String::new(),
        };
        inner.inflight.insert(action.id.clone(), action);
        let mut ack = AgentAck {
            action_id: "a1".into(),
            ok: true,
            error: String::new(),
            previous_paths: BTreeMap::from([(String::new(), r"C:\Pictures\old.png".into())]),
            previous_fit: Some("fit".into()),
        };
        apply_agent_ack(&mut inner, &ack);
        assert_eq!(
            inner.previous_wallpapers.get("").map(String::as_str),
            Some(r"C:\Pictures\old.png")
        );
        assert_eq!(inner.previous_fit.as_deref(), Some("fit"));
        assert_eq!(
            inner.wallpaper.last_applied_path.as_deref(),
            Some(r"C:\Pictures\new.png")
        );

        // A stale duplicate ack (already removed from inflight) is ignored.
        ack.ok = false;
        ack.error = "late failure".into();
        apply_agent_ack(&mut inner, &ack);
        assert!(inner.wallpaper.last_error.is_none());
        assert_eq!(
            inner.previous_wallpapers.get("").map(String::as_str),
            Some(r"C:\Pictures\old.png")
        );
    }

    #[test]
    fn backend_candidates_fall_back_from_cuda_only() {
        assert_eq!(backend_candidates("cuda"), vec!["cuda", "vulkan", "cpu"]);
        assert_eq!(backend_candidates("auto"), vec!["cuda", "vulkan", "cpu"]);
        assert_eq!(backend_candidates("vulkan"), vec!["vulkan"]);
        assert_eq!(backend_candidates("cpu"), vec!["cpu"]);
    }

    #[test]
    fn pick_backend_skips_cuda_without_a_visible_cuda_device() {
        let all = ["cuda", "vulkan", "cpu"];
        let installed = |k: &str| all.contains(&k);
        // Installed but unusable CUDA (e.g. GPU-PV guest where cuInit fails):
        // auto and explicit cuda both fall back to Vulkan.
        for want in ["cuda", "auto"] {
            assert_eq!(
                pick_backend(&backend_candidates(want), &installed, &|_| false),
                Some("vulkan")
            );
        }
        // Usable CUDA is picked for auto and explicit cuda.
        for want in ["cuda", "auto"] {
            assert_eq!(
                pick_backend(&backend_candidates(want), &installed, &|_| true),
                Some("cuda")
            );
        }
        // CUDA installed, Vulkan missing, CUDA unusable -> CPU.
        let cuda_and_cpu = |k: &str| k == "cuda" || k == "cpu";
        assert_eq!(
            pick_backend(&backend_candidates("cuda"), &cuda_and_cpu, &|_| false),
            Some("cpu")
        );
        // Nothing usable -> None (caller reports the missing engine).
        assert_eq!(pick_backend(&backend_candidates("cuda"), &|_| false, &|_| false), None);
        // Explicit vulkan/cpu stay strict: never fall back to another backend.
        assert_eq!(pick_backend(&backend_candidates("vulkan"), &|_| false, &|_| true), None);
        assert_eq!(
            pick_backend(&backend_candidates("vulkan"), &|k| k == "cpu", &|_| true),
            None
        );
        assert_eq!(
            pick_backend(&backend_candidates("cpu"), &installed, &|_| true),
            Some("cpu")
        );
    }

    #[test]
    fn gpu_memory_estimate_includes_working_set_and_minimum_resident_weights() {
        let p = params_at(1920, 1080);
        // GPU working set: 2073600/1024 + 1024 = 3049 MB (auto_fit + tiling).
        assert_eq!(p.estimated_runtime_memory_mb(true), 3049);
        // CPU working set: 2073600/512 + 512 = 4562 MB (weights added below).
        assert_eq!(p.estimated_runtime_memory_mb(false), 4562);
        // 1920x1080 on a 512x512-sized model would be: 256 + 1024 = 1280 MB.
        let small = params_at(512, 512);
        assert_eq!(small.estimated_runtime_memory_mb(true), 1280);
        assert_eq!(small.estimated_runtime_memory_mb(false), 1024);

        // VRAM floor = working set + minimum resident weights (25%) + reserve.
        assert_eq!(GPU_MIN_RESIDENT_WEIGHT_DIVISOR, 4);
        assert_eq!(gpu_required_vram_mb(&p, MODEL_2G), 3049 + 2048 / 4 + VRAM_MARGIN_MB);
        assert_eq!(gpu_required_vram_mb(&p, MODEL_2G), 3817);
        // CPU requirement = full weights + CPU working set + reserve.
        assert_eq!(
            cpu_required_ram_mb(&p, MODEL_2G),
            p.estimated_total_memory_mb(MODEL_2G, false) + RAM_MARGIN_MB
        );
        assert_eq!(cpu_required_ram_mb(&p, MODEL_2G), 2048 + 4562 + 256);
        // GPU host RAM = working set + offloaded weights + reserve. With 4072
        // MB free only 767 MB can be reserved for weights, so the other 1281 MB
        // of the 2 GiB model must be offloaded.
        let budget = gpu_resident_weight_budget_mb(&p, 4072);
        assert_eq!(budget, 4072 - 3049 - 256);
        assert_eq!(budget, 767);
        assert_eq!(gpu_offloaded_weights_mb(MODEL_2G, budget), 2048 - 767);
        assert_eq!(
            gpu_required_host_ram_mb(&p, MODEL_2G, budget),
            3049 + 1281 + RAM_MARGIN_MB
        );
        // Plenty of VRAM (8 GB card with 7107 MB free): the 2 GiB model fits
        // entirely, so host RAM only covers the working set + reserve.
        let roomy_budget = gpu_resident_weight_budget_mb(&p, 7107);
        assert_eq!(roomy_budget, 7107 - 3049 - 256);
        assert_eq!(gpu_offloaded_weights_mb(MODEL_2G, roomy_budget), 0);
        assert_eq!(gpu_required_host_ram_mb(&p, MODEL_2G, roomy_budget), 3049 + 256);
        // The CPU estimate still includes full weights and is more demanding.
        assert!(cpu_required_ram_mb(&p, MODEL_2G) > gpu_required_host_ram_mb(&p, MODEL_2G, budget));
        assert_eq!((RAM_MARGIN_MB, VRAM_MARGIN_MB), (256, 256));
    }

    #[test]
    fn gpu_memory_requires_working_set_plus_resident_floor() {
        let p = params_at(1920, 1080);
        let required = gpu_required_vram_mb(&p, MODEL_2G);
        assert_eq!(required, 3817);
        // Exactly the required free VRAM is enough.
        let exact = vec![dev("Vulkan0", "vulkan", required, 16384)];
        assert!(evaluate_gpu_memory(&exact, "vulkan", "", &p, MODEL_2G, 16384).is_ok());
        // One MiB short is refused with the numbers in the message.
        let short = vec![dev("Vulkan0", "vulkan", required - 1, 16384)];
        let msg = evaluate_gpu_memory(&short, "vulkan", "", &p, MODEL_2G, 16384).expect_err("must reject");
        assert!(msg.contains(&format!("{} MB free VRAM", required - 1)), "{msg}");
        assert!(msg.contains(&format!("{required} MB is required")), "{msg}");
        assert!(msg.contains("256 MB reserve"), "{msg}");
        // Regression cases from the bug report: an 8 GB card reporting 4072 MB
        // or 7107 MB free must be accepted for 1920x1080 because auto_fit
        // offloads weights and the VAE is tiled; the old strict formula asked
        // for > 9 GB and forced CPU.
        for free_mb in [4072, 7107, 7259] {
            let card = vec![dev("Vulkan0", "vulkan", free_mb, 8188)];
            assert!(
                evaluate_gpu_memory(&card, "vulkan", "", &p, MODEL_2G, 16384).is_ok(),
                "8 GB card with {free_mb} MB free should run 1080p"
            );
        }
    }

    #[test]
    fn gpu_memory_allows_8gb_card_for_sdxl_1080p_with_offload() {
        // Bug report: CUDA0 7107/8187 MB free; 1920x1080 with a 6.6 GB
        // (6758 MiB) Illustrious/SDXL model and a 4.3 GB (4403 MiB) model.
        // Old gate demanded 14147 MB and 11835 MB respectively.
        let p = params_at(1920, 1080);
        let avail_ram = 32_000;
        let cuda = vec![dev("CUDA0", "cuda", 7107, 8187)];
        for weights_mb in [6758u64, 4403u64] {
            let model = weights_mb * 1024 * 1024;
            let required_vram = gpu_required_vram_mb(&p, model);
            assert!(required_vram < 7107, "{weights_mb} MiB model needs {required_vram} MB");
            let budget = gpu_resident_weight_budget_mb(&p, 7107);
            // The host-RAM check includes weights that do not fit in the cap.
            let offload = gpu_offloaded_weights_mb(model, budget);
            assert!(gpu_required_host_ram_mb(&p, model, budget) < avail_ram);
            let picked = evaluate_gpu_memory(&cuda, "cuda", "CUDA0", &p, model, avail_ram)
                .unwrap_or_else(|e| panic!("{weights_mb} MiB model must run on 8 GB card: {e}"));
            assert_eq!(picked.name, "CUDA0");
            if weights_mb == 6758 {
                assert_eq!(required_vram, 3049 + 6758 / 4 + 256);
                assert_eq!(budget, 7107 - 3049 - 256);
                assert_eq!(offload, 6758 - budget);
            }
        }
        // A genuinely exhausted GPU still falls back: 1024 MB free is far
        // below the 4994 MB floor for the 6.6 GB model at 1080p.
        let low = vec![dev("CUDA0", "cuda", 1024, 8188)];
        let msg = evaluate_gpu_memory(&low, "cuda", "", &p, 6758 * 1024 * 1024, avail_ram)
            .expect_err("1024 MB free must be refused");
        assert!(msg.contains("1024 MB free VRAM"), "{msg}");
    }

    #[test]
    fn gpu_memory_unknown_or_wrong_backend_is_never_viable() {
        let p = params_at(512, 512);
        let model = 512 * 1024 * 1024u64;
        // Empty device list.
        let msg = evaluate_gpu_memory(&[], "vulkan", "", &p, model, 16384).unwrap_err();
        assert!(msg.contains("no vulkan GPU device"), "{msg}");
        // Only the CPU device listed by a GPU engine build: never enough for GPU.
        let cpu_only = vec![dev("CPU", "cpu", 16384, 16384)];
        let msg = evaluate_gpu_memory(&cpu_only, "vulkan", "", &p, model, 16384).expect_err("cpu device must not satisfy vulkan");
        assert!(msg.contains("no vulkan GPU device"), "{msg}");
        assert!(msg.contains("CPU [cpu]"), "{msg}");
        // Explicitly requesting "CPU" on a GPU backend is rejected.
        let mixed = vec![dev("CPU", "cpu", 16384, 16384), dev("Vulkan0", "vulkan", 8192, 8192)];
        let msg = evaluate_gpu_memory(&mixed, "vulkan", "CPU", &p, model, 16384).expect_err("cpu device request on gpu backend");
        assert!(msg.contains("requested vulkan device 'CPU' is not available"), "{msg}");
        assert!(msg.contains("vulkan0"), "{msg}");
        // Zero total memory (unknown VRAM) is refused for automatic and explicit requests.
        let unknown = vec![dev("Vulkan0", "vulkan", 0, 0)];
        assert!(evaluate_gpu_memory(&unknown, "vulkan", "", &p, model, 16384).is_err());
        let msg = evaluate_gpu_memory(&unknown, "vulkan", "Vulkan0", &p, model, 16384).unwrap_err();
        assert!(msg.contains("does not report its memory size"), "{msg}");
        // Zero free VRAM is refused even when total memory is known.
        let exhausted = vec![dev("Vulkan0", "vulkan", 0, 8192)];
        let msg = evaluate_gpu_memory(&exhausted, "vulkan", "", &p, model, 16384).unwrap_err();
        assert!(msg.contains("0 MB free VRAM"), "{msg}");
        // Automatic selection skips an entry with unknown memory.
        let two = vec![dev("Vulkan0", "vulkan", 0, 0), dev("Vulkan1", "vulkan", 8000, 8000)];
        let picked = evaluate_gpu_memory(&two, "vulkan", "", &p, model, 16384).expect("second device valid");
        assert_eq!(picked.name, "Vulkan1");
        // Host RAM is required for the GPU attempt too; 0 means unknown.
        // At 8192 MB free the small model fits entirely; host need = working
        // set (1280) + reserve (256) = 1536 MB.
        let good = vec![dev("Vulkan0", "vulkan", 8192, 8192)];
        let host = gpu_required_host_ram_mb(&p, model, gpu_resident_weight_budget_mb(&p, 8192));
        assert_eq!(host, 1280 + 256);
        let msg = evaluate_gpu_memory(&good, "vulkan", "", &p, model, 0).unwrap_err();
        assert!(msg.contains("host RAM could not be determined"), "{msg}");
        let msg = evaluate_gpu_memory(&good, "vulkan", "", &p, model, host - 1).unwrap_err();
        assert!(msg.contains(&format!("{} MB free host RAM", host - 1)), "{msg}");
        assert!(msg.contains(&format!("{host} MB is required")), "{msg}");
    }

    #[test]
    fn cpu_memory_requires_engine_and_full_estimate() {
        let p = params_at(1920, 1080);
        let need = cpu_required_ram_mb(&p, MODEL_2G);
        assert!(evaluate_cpu_memory(true, need, need).is_ok());
        let msg = evaluate_cpu_memory(true, need, need - 1).unwrap_err();
        assert!(msg.contains(&format!("{} MB free RAM", need - 1)), "{msg}");
        assert!(msg.contains(&format!("{need} MB is required")), "{msg}");
        let msg = evaluate_cpu_memory(true, need, 0).unwrap_err();
        assert!(msg.contains("host RAM could not be determined"), "{msg}");
        let msg = evaluate_cpu_memory(false, need, need * 4).unwrap_err();
        assert!(msg.contains("not installed"), "{msg}");
    }

    #[test]
    fn memory_decision_falls_back_to_cpu_when_gpu_short_and_cpu_fits() {
        let p = params_at(1920, 1080);
        let vram_need = gpu_required_vram_mb(&p, MODEL_2G);
        assert_eq!(vram_need, 3817);
        let cpu_need = cpu_required_ram_mb(&p, MODEL_2G);
        // A GPU card with only 2048 MB free is below the 3817 MB floor for
        // 1920x1080 + 2 GiB model, but the host has enough RAM for CPU.
        let short_gpu: Result<Vec<DeviceInfo>, String> = Ok(vec![dev("Vulkan0", "vulkan", 2048, 8188)]);
        let avail = cpu_need + 1024;
        match decide_memory("vulkan", &p, MODEL_2G, Some(&short_gpu), "", avail, true) {
            MemoryDecision::FallbackToCpu(reason) => {
                assert!(reason.contains("2048 MB free VRAM"), "{reason}");
                assert!(reason.contains(&format!("{vram_need} MB is required")), "{reason}");
            }
            other => panic!("expected CPU fallback, got {other:?}"),
        }
        // Without the CPU engine the same job is refused with both reasons.
        match decide_memory("vulkan", &p, MODEL_2G, Some(&short_gpu), "", avail, false) {
            MemoryDecision::Refuse(reason) => {
                assert!(reason.contains("GPU backend 'vulkan' cannot run"), "{reason}");
                assert!(reason.contains("2048 MB free VRAM"), "{reason}");
                assert!(reason.contains("CPU fallback is also unavailable"), "{reason}");
                assert!(reason.contains("not installed"), "{reason}");
            }
            other => panic!("expected refusal, got {other:?}"),
        }
        // Both GPU and CPU memory insufficient: refusal names both with numbers.
        match decide_memory("vulkan", &p, MODEL_2G, Some(&short_gpu), "", cpu_need - 1, true) {
            MemoryDecision::Refuse(reason) => {
                assert!(reason.contains("GPU backend 'vulkan' cannot run"), "{reason}");
                assert!(reason.contains("2048 MB free VRAM"), "{reason}");
                assert!(reason.contains("CPU fallback is also unavailable"), "{reason}");
                assert!(reason.contains(&format!("{} MB free RAM", cpu_need - 1)), "{reason}");
                assert!(reason.contains(&format!("{cpu_need} MB is required")), "{reason}");
            }
            other => panic!("expected refusal, got {other:?}"),
        }
        // Plenty of VRAM (8 GB card, 7107 MB free) runs on the GPU backend
        // with offload instead of falling back to CPU.
        let enough_gpu: Result<Vec<DeviceInfo>, String> = Ok(vec![dev("Vulkan0", "vulkan", 7107, 8188)]);
        assert_eq!(
            decide_memory("vulkan", &p, MODEL_2G, Some(&enough_gpu), "", avail, true),
            MemoryDecision::Run
        );
        // Enough VRAM and RAM: run on the resolved GPU backend, even when the
        // CPU engine is not installed.
        let ok_gpu: Result<Vec<DeviceInfo>, String> = Ok(vec![dev("Vulkan0", "vulkan", vram_need + 100, 16384)]);
        assert_eq!(
            decide_memory("vulkan", &p, MODEL_2G, Some(&ok_gpu), "", cpu_need + 1024, true),
            MemoryDecision::Run
        );
        assert_eq!(
            decide_memory("vulkan", &p, MODEL_2G, Some(&ok_gpu), "", cpu_need + 1024, false),
            MemoryDecision::Run
        );
        // Host RAM must cover offloaded weights: with just the VRAM floor
        // (3817 MB free) 1536 MB of the 2 GiB model must live in host RAM, so
        // the GPU attempt needs 4841 MB RAM; 4000 MB is not enough even though
        // the CPU backend (6866 MB) is even larger.
        let tight_gpu: Result<Vec<DeviceInfo>, String> = Ok(vec![dev("Vulkan0", "vulkan", vram_need, 16384)]);
        match decide_memory("vulkan", &p, MODEL_2G, Some(&tight_gpu), "", 4000, true) {
            MemoryDecision::Refuse(reason) => {
                assert!(reason.contains("only 4000 MB free host RAM"), "{reason}");
                assert!(reason.contains("4841 MB is required"), "{reason}");
            }
            other => panic!("expected refusal, got {other:?}"),
        }
        // A different backend's device cannot satisfy the GPU check.
        let cuda_only: Result<Vec<DeviceInfo>, String> = Ok(vec![dev("CUDA0", "cuda", 16384, 16384)]);
        assert!(matches!(
            decide_memory("vulkan", &p, MODEL_2G, Some(&cuda_only), "", avail, true),
            MemoryDecision::FallbackToCpu(_)
        ));
        assert!(matches!(
            decide_memory("vulkan", &p, MODEL_2G, Some(&cuda_only), "", avail, false),
            MemoryDecision::Refuse(_)
        ));
        // An explicit GPU device that cannot be used (e.g. "CPU") triggers the
        // same fallback/refusal handling instead of a hard GPU run.
        let mixed: Result<Vec<DeviceInfo>, String> = Ok(vec![
            dev("CPU", "cpu", 16384, 16384),
            dev("Vulkan0", "vulkan", 16384, 16384),
        ]);
        assert!(matches!(
            decide_memory("vulkan", &p, MODEL_2G, Some(&mixed), "CPU", avail, true),
            MemoryDecision::FallbackToCpu(_)
        ));
    }

    #[test]
    fn memory_decision_treats_probe_errors_and_zero_ram_as_not_viable() {
        let p = params_at(512, 512);
        let model = 512 * 1024 * 1024u64;
        let cpu_need = cpu_required_ram_mb(&p, model);
        let probe_err: Result<Vec<DeviceInfo>, String> = Err("device probe timed out".into());
        match decide_memory("vulkan", &p, model, Some(&probe_err), "", cpu_need, true) {
            MemoryDecision::FallbackToCpu(reason) => {
                assert!(reason.contains("GPU device probe failed: device probe timed out"), "{reason}");
            }
            other => panic!("expected fallback, got {other:?}"),
        }
        match decide_memory("vulkan", &p, model, Some(&probe_err), "", cpu_need - 1, true) {
            MemoryDecision::Refuse(reason) => {
                assert!(reason.contains("GPU device probe failed"), "{reason}");
                assert!(reason.contains("CPU fallback is also unavailable"), "{reason}");
            }
            other => panic!("expected refusal, got {other:?}"),
        }
        // Missing probe result (None) for a GPU backend is never viable.
        assert!(matches!(
            decide_memory("vulkan", &p, model, None, "", cpu_need, true),
            MemoryDecision::FallbackToCpu(_)
        ));
        // Unknown host RAM (0) is never viable for either backend.
        let ok_gpu: Result<Vec<DeviceInfo>, String> = Ok(vec![dev("Vulkan0", "vulkan", 16384, 16384)]);
        match decide_memory("vulkan", &p, model, Some(&ok_gpu), "", 0, true) {
            MemoryDecision::Refuse(reason) => {
                assert!(reason.contains("host RAM could not be determined"), "{reason}");
            }
            other => panic!("expected refusal, got {other:?}"),
        }
        // CPU-resolved jobs enforce the CPU RAM rule and report it directly.
        match decide_memory("cpu", &p, model, None, "", cpu_need - 1, true) {
            MemoryDecision::Refuse(reason) => {
                assert!(reason.contains("CPU backend"), "{reason}");
                assert!(reason.contains(&format!("{} MB free RAM", cpu_need - 1)), "{reason}");
            }
            other => panic!("expected refusal, got {other:?}"),
        }
        assert_eq!(decide_memory("cpu", &p, model, None, "", cpu_need, true), MemoryDecision::Run);
        assert!(matches!(
            decide_memory("cpu", &p, model, None, "", cpu_need, false),
            MemoryDecision::Refuse(r) if r.contains("not installed")
        ));
        assert!(matches!(
            decide_memory("cpu", &p, model, None, "", 0, true),
            MemoryDecision::Refuse(r) if r.contains("host RAM could not be determined")
        ));
    }

    #[test]
    fn device_matching_is_restricted_to_the_requested_backend() {
        let devs = vec![
            dev("CPU", "cpu", 16384, 16384),
            dev("Vulkan0", "vulkan", 8000, 8192),
            dev("CUDA0", "cuda", 6000, 8192),
        ];
        // "CPU" must never be picked for a GPU backend even though the GPU
        // engine build lists the CPU device.
        let err = match_backend_device(&devs, "vulkan", "CPU").unwrap_err();
        assert!(err.contains("not available for the vulkan backend"), "{err}");
        assert!(err.contains("CPU [cpu]"), "{err}");
        // Matching GPU devices by id or name is case-insensitive.
        assert_eq!(match_backend_device(&devs, "vulkan", "vulkan0").unwrap().name, "Vulkan0");
        assert_eq!(match_backend_device(&devs, "vulkan", "VULKAN0").unwrap().name, "Vulkan0");
        assert_eq!(match_backend_device(&devs, "cuda", "cuda0").unwrap().name, "CUDA0");
        // A CUDA device cannot satisfy a Vulkan request.
        assert!(match_backend_device(&devs, "vulkan", "CUDA0").is_err());
        // CPU backend resolves its own CPU device.
        assert_eq!(match_backend_device(&devs, "cpu", "cpu").unwrap().name, "CPU");
        // Effective device requests ignore the global GPU preference on CPU.
        assert_eq!(effective_device_request("cpu", None, "Vulkan0"), "");
        assert_eq!(effective_device_request("cpu", Some(" CPU "), "Vulkan0"), "CPU");
        assert_eq!(effective_device_request("vulkan", None, " Vulkan0 "), "Vulkan0");
        assert_eq!(effective_device_request("vulkan", Some("CUDA0"), "Vulkan0"), "CUDA0");
        assert_eq!(effective_device_request("vulkan", Some("  "), "Vulkan0"), "Vulkan0");
    }
}
