//! `WallpaperAIService.exe` — background service for Wallpaper AI.
//!
//! Started by the Windows Service Control Manager (`WallpaperAIService`) in
//! session 0 as LocalSystem. Owns settings, history, schedules, the job queue
//! and the inference worker child process. The GUI and the per-user agent talk
//! to it over the `\\.\pipe\WallpaperAI` named pipe.
//!
//! `--console` runs the same core in the foreground for diagnostics.

#![cfg_attr(not(debug_assertions), windows_subsystem = "console")]

mod appmetrics;
mod logfile;
mod loops;
mod runner;
mod server;
mod service;
mod state;
mod update_guard;
mod winsession;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use wallpaper_core::paths;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--version") {
        println!("WallpaperAIService {}", wallpaper_core::VERSION);
        return;
    }
    // Move any legacy %LocalAppData%\WallpaperAI data into the shared
    // %ProgramData%\WallpaperAI folder before logging, settings or the DB are
    // opened. Safe to call repeatedly.
    paths::migrate_legacy_data();
    if args.iter().any(|a| a == "--console") {
        let code = run_console();
        std::process::exit(code);
    }
    // SCM services have no usable stderr: write diagnostics to the machine-wide
    // service log in %ProgramData%\WallpaperAI\logs\service.log.
    init_logging(paths::program_data_dir().join("logs").join("service.log"));
    if let Err(e) = service::run_service() {
        tracing::error!("Failed to start WallpaperAIService: {e}");
        std::process::exit(1);
    }
}

fn run_console() -> i32 {
    // Console mode logs into the per-user log folder (or an explicit override).
    let log_path = match std::env::var("WALLPAPER_AI_LOG_FILE") {
        Ok(p) if !p.trim().is_empty() => PathBuf::from(p),
        _ => paths::user_logs_dir().join("service.log"),
    };
    init_logging(log_path);
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(8)
        .thread_name("wallpaper-service")
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(e) => {
            eprintln!("Failed to build runtime: {e}");
            return 1;
        }
    };
    let stop = Arc::new(AtomicBool::new(false));
    {
        let stop = stop.clone();
        runtime.spawn(async move {
            let _ = tokio::signal::ctrl_c().await;
            stop.store(true, Ordering::SeqCst);
        });
    }
    match runtime.block_on(run_core(stop)) {
        Ok(()) => 0,
        Err(e) => {
            tracing::error!("Service core failed: {e}");
            1
        }
    }
}

pub fn init_logging(path: PathBuf) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::env::set_var("WALLPAPER_AI_LOG_FILE", &path);
    let logger = logfile::BackendLog::new(path);
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_ansi(false)
        .with_writer(logger)
        .try_init();
    tracing::info!("Logging active: file + console + Windows Event Log (source WallpaperAIService)");
}

/// Wait until the shared stop flag is set.
async fn wait_for_stop(stop: &AtomicBool) {
    while !stop.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Shared async core used by both the SCM service and `--console`.
pub async fn run_core(stop: Arc<AtomicBool>) -> Result<(), String> {
    paths::migrate_legacy_data();
    let app_home = paths::app_home();
    let user_data = paths::user_data_dir();
    tracing::info!(
        "WallpaperAIService {} starting: home={} data={}",
        wallpaper_core::VERSION,
        app_home.display(),
        user_data.display()
    );

    // Acquire the control pipe before opening state/DB so a duplicate process
    // exits cleanly instead of running a second runner/scheduler or retrying
    // the pipe forever.
    let initial_pipe = match server::bind_initial_pipe(&stop).await {
        server::InitialPipe::Bound(pipe) => pipe,
        server::InitialPipe::Duplicate => {
            tracing::warn!("WallpaperAIService duplicate instance exiting");
            return Ok(());
        }
        server::InitialPipe::Stopped => {
            tracing::info!("Stop requested before control pipe start; shutting down");
            return Ok(());
        }
    };

    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    // Fast phase: settings, DB and state only. Heavy work (folder creation,
    // library scans, engine probes, history pruning) runs in `initialize`
    // below, after the control pipe is already accepting connections.
    let state = state::AppState::new(app_home.clone(), user_data.clone(), tx)?;

    // Bring up the named pipe first so clients can connect immediately and
    // receive Pong (Ping) or the `starting` error while initialization runs.
    let s_server = state.clone();
    let server_task = tokio::spawn(async move {
        server::run_pipe_server(s_server, initial_pipe).await;
    });
    tracing::info!("Control pipe server started; initializing service state");

    if stop.load(Ordering::SeqCst) {
        tracing::info!("Stop requested before initialization; shutting down");
        server_task.abort();
        tracing::info!("WallpaperAIService stopped");
        return Ok(());
    }

    // Heavy phase on the blocking pool so pipe connections and Ping requests
    // stay responsive; wait for it while still honoring a stop request.
    let init_state = state.clone();
    let mut init_task = tokio::task::spawn_blocking(move || init_state.initialize());
    let stopped_during_init = tokio::select! {
        result = &mut init_task => {
            match result {
                Ok(()) => tracing::info!("Service initialization completed"),
                Err(e) if e.is_panic() => tracing::error!(
                    "Service initialization panicked; continuing with partially initialized state: {e}"
                ),
                Err(e) => tracing::error!("Service initialization failed: {e}"),
            }
            false
        }
        _ = wait_for_stop(&stop) => {
            tracing::info!("Stop requested during service initialization");
            true
        }
    };
    if stopped_during_init {
        server_task.abort();
        tracing::info!("WallpaperAIService stopped");
        return Ok(());
    }
    // Start the runner and background loops before advertising readiness so
    // every request dispatched after `mark_ready` has its consumers in place.
    let s_runner = state.clone();
    let runner_task = tokio::spawn(async move {
        runner::run_runner(s_runner, rx).await;
    });
    let s_loops = state.clone();
    let loops_task = tokio::spawn(async move {
        loops::run_background_loops(s_loops).await;
    });

    // Never leave the pipe permanently unready because a non-critical scan
    // or probe failed (failures were logged above). If initialization was
    // abandoned by a stop request we already returned above.
    state.mark_ready();

    tracing::info!("WallpaperAIService is running");
    wait_for_stop(&stop).await;

    tracing::info!("WallpaperAIService stopping");
    state.inner.lock().unwrap().shutdown = true;
    let _ = state.job_tx.send(runner::JobCommand::Shutdown);
    let _ = tokio::time::timeout(Duration::from_secs(8), runner_task).await;
    server_task.abort();
    loops_task.abort();
    tracing::info!("WallpaperAIService stopped");
    Ok(())
}
