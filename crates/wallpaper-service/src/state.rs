//! Shared in-memory state owned by the background service.

use crate::runner::JobCommand;
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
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
    pub shutdown: bool,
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
        let want = requested
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .or_else(|| {
                let s = settings.device.trim();
                if s.is_empty() {
                    None
                } else {
                    Some(s.to_string())
                }
            });
        let Some(want) = want else {
            return Ok(String::new());
        };
        let dir = self.app_home.join("engines").join(backend_key);
        if !dir.join("stable-diffusion.dll").is_file() {
            return Ok(String::new());
        }
        let devices = self.probe_engine(&dir, backend_key)?;
        if let Some(d) = devices
            .iter()
            .find(|d| d.id.eq_ignore_ascii_case(&want) || d.name.eq_ignore_ascii_case(&want))
        {
            return Ok(d.name.clone());
        }
        let available: Vec<String> = devices.iter().map(|d| d.id.clone()).collect();
        Err(format!(
            "The device '{want}' is not available for the {backend_key} backend (available: {})",
            if available.is_empty() {
                "none".to_string()
            } else {
                available.join(", ")
            }
        ))
    }

    pub fn queue_len(&self) -> usize {
        self.inner.lock().unwrap().queue.len()
    }

    /// Validate and enqueue a generation job. Returns the queued job.
    pub fn enqueue_job(&self, mut params: GenerationParams, priority: i32) -> Result<Job, String> {
        params.validate()?;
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
        if params.fit_to_desktop && (params.target_width < 64 || params.target_height < 64) {
            let Some((w, h)) = self.desktop_target_size() else {
                return Err(
                    "Desktop fit was requested but the desktop resolution is unknown (no monitor has reported its size yet)".into(),
                );
            };
            params.target_width = w.max(64);
            params.target_height = h.max(64);
        }
        let (backend_key, engine_dir) = self.resolve_backend(&settings, params.backend.as_deref());
        if !engine_dir.join("stable-diffusion.dll").is_file() {
            return Err(format!(
                "The selected {backend_key} inference engine is not installed (missing {})",
                engine_dir.join("stable-diffusion.dll").display()
            ));
        }
        // Reject unknown device selections early instead of failing inside the worker.
        let _ = self.resolve_device(&settings, params.device.as_deref(), &backend_key)?;
        let presence = self.presence();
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
        };
        {
            let mut inner = self.inner.lock().unwrap();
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
            if let Some(action) = inner.inflight.remove(&ack.action_id) {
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
    use super::{backend_candidates, pick_backend, pick_notification_job};
    use wallpaper_core::*;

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
        }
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
}
