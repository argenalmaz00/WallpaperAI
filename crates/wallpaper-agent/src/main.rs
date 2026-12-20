#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! `WallpaperAIUserAgent.exe` — per-user companion process that runs in the
//! interactive desktop session (started for every user at sign-in through the
//! machine-wide HKLM Run entry).
//!
//! The background service runs in session 0 and cannot touch the user's
//! desktop, so it queues wallpaper actions. This agent polls the service over
//! the control pipe, executes apply / restore / notify actions with the
//! Windows Shell APIs and reports back the result. It also owns the tray icon:
//! a left click opens the app window; the right-click menu offers
//! Generate, Generate quiet and Exit, and reports user presence (idle time and
//! desktop lock state) to the service. Quiet/background generation is shown
//! in an agent-owned non-activating popup with live progress and a Cancel
//! button; ordinary foreground generation in the open GUI stays silent.

mod icon;
mod popup;
mod shell;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use wallpaper_core::*;
use wallpaper_ipc::{request_timeout, Request, Response};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--version") {
        println!("WallpaperAIUserAgent {}", VERSION);
        return;
    }
    let once = args.iter().any(|a| a == "--once");

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .init();

    // One agent per desktop session.
    if !once && !shell::acquire_single_instance() {
        tracing::info!("Another Wallpaper AI agent is already running in this session");
        return;
    }

    let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("runtime error: {e}");
            std::process::exit(1);
        }
    };
    runtime.block_on(async move {
        let shell = shell::Shell::new();
        let popup = popup::NotificationPopup::new();
        let mut pending_ack: Option<AgentAck> = None;
        let mut poll_counter: u64 = 0;
        let mut monitors: Vec<MonitorInfo> = shell.enumerate_monitors();
        let mut last_monitor_refresh = std::time::Instant::now();
        let stop = Arc::new(AtomicBool::new(false));
        let session_id = shell::current_session_id();
        let user = std::env::var("USERNAME").unwrap_or_else(|_| "user".into());
        let mut exiting = false;
        tracing::info!("Wallpaper AI user agent started (pid {})", std::process::id());

        loop {
            // Tray click / menu handling. The tray window and notification
            // popup live on this thread, so pumping messages here keeps both
            // interactive.
            shell::pump_messages();
            handle_popup_cancel(&popup).await;
            if let Some(action) = shell::take_tray_action() {
                match action {
                    shell::TrayAction::OpenGui => {
                        if !shell::signal_gui_show() {
                            if let Err(e) = shell::launch_gui() {
                                shell.notify("Wallpaper AI", &format!("Could not open the app: {e}"));
                            }
                        }
                    }
                    shell::TrayAction::Generate => tray_generate(&shell, false).await,
                    shell::TrayAction::GenerateQuiet => tray_generate(&shell, true).await,
                    shell::TrayAction::Exit => {
                        tracing::info!("Exit selected in the tray menu; closing the client and agent");
                        shell::signal_gui_quit();
                        exiting = true;
                    }
                }
            }
            if exiting {
                break;
            }
            if poll_counter % 8 == 0 && last_monitor_refresh.elapsed() >= Duration::from_secs(5) {
                monitors = shell.enumerate_monitors();
                last_monitor_refresh = std::time::Instant::now();
            }
            let poll = AgentPoll {
                user: user.clone(),
                session_id,
                monitors: monitors.clone(),
                ack: pending_ack.take(),
                ping_only: false,
                idle_secs: sysinfo::idle_seconds(),
                session_locked: sysinfo::session_locked(session_id).unwrap_or(false),
            };
            let req = Request::AgentPoll { poll };
            match request_timeout(&req, Duration::from_secs(10)).await {
                Ok(Response::AgentActions {
                    actions,
                    notification_job,
                    ..
                }) => {
                    popup.sync(notification_job.as_ref());
                    for action in actions {
                        let ack = run_action(&shell, &action);
                        pending_ack = Some(ack);
                        if once {
                            // In `--once` mode deliver the ack immediately.
                            let ack2 = pending_ack.take();
                            let poll = AgentPoll {
                                user: user.clone(),
                                session_id,
                                monitors: monitors.clone(),
                                ack: ack2,
                                ping_only: true,
                                idle_secs: sysinfo::idle_seconds(),
                                session_locked: sysinfo::session_locked(session_id).unwrap_or(false),
                            };
                            let _ = request_timeout(&Request::AgentPoll { poll }, Duration::from_secs(10)).await;
                        }
                    }
                    poll_counter += 1;
                }
                Ok(Response::Error { message, .. }) => {
                    tracing::warn!("Service rejected agent poll: {message}");
                    popup.sync(None);
                    sleep_pumping(&popup, Duration::from_millis(1500)).await;
                }
                Ok(_) => {
                    // Unexpected response; keep polling.
                }
                Err(e) => {
                    if poll_counter == 0 || poll_counter % 40 == 0 {
                        tracing::debug!("Waiting for the Wallpaper AI service: {e}");
                    }
                    popup.sync(None);
                    sleep_pumping(&popup, Duration::from_millis(1200)).await;
                }
            }
            if once {
                break;
            }
            sleep_pumping(&popup, Duration::from_millis(700)).await;
            if stop.load(Ordering::SeqCst) {
                break;
            }
        }
        popup.hide();
        shell.shutdown();
    });
}

/// Deliver a Cancel click from the quiet-generation popup to the service.
async fn handle_popup_cancel(popup: &popup::NotificationPopup) {
    let Some(job_id) = popup.take_cancel_request() else {
        return;
    };
    match request_timeout(
        &Request::CancelGeneration {
            job_id: job_id.clone(),
        },
        Duration::from_secs(5),
    )
    .await
    {
        Ok(Response::Ok) => {
            tracing::info!("Cancellation requested for job {job_id} from the notification popup")
        }
        Ok(Response::Error { message, .. }) => {
            tracing::warn!("Cancel request for job {job_id} was rejected: {message}");
            popup.cancel_failed();
        }
        Ok(_) => {
            tracing::warn!("Unexpected response to cancel request for job {job_id}");
            popup.cancel_failed();
        }
        Err(e) => {
            tracing::warn!("Cancel request for job {job_id} failed: {e}");
            popup.cancel_failed();
        }
    }
}

/// Sleep while keeping the tray icon and notification popup responsive.
async fn sleep_pumping(popup: &popup::NotificationPopup, total: Duration) {
    let mut left = total;
    while !left.is_zero() {
        let step = left.min(Duration::from_millis(50));
        tokio::time::sleep(step).await;
        left = left.saturating_sub(step);
        shell::pump_messages();
        handle_popup_cancel(popup).await;
    }
}

fn run_action(shell: &shell::Shell, action: &WallpaperAction) -> AgentAck {    let mut ack = AgentAck {
        action_id: action.id.clone(),
        ok: true,
        error: String::new(),
        previous_paths: Default::default(),
        previous_fit: None,
    };
    match &action.kind {
        WallpaperActionKind::Apply { path, monitor_id, fit } => {
            tracing::info!("Applying wallpaper {path} (monitor='{monitor_id}', fit={fit})");
            let previous_fit = shell.desktop_fit();
            match shell.apply(path, monitor_id, fit) {
                Ok(prev) => {
                    ack.previous_paths = prev;
                    ack.previous_fit = Some(previous_fit);
                }
                Err(e) => {
                    ack.ok = false;
                    ack.error = e;
                }
            }
        }
        WallpaperActionKind::Restore { paths, fit } => {
            tracing::info!("Restoring previous wallpaper layout ({} entries)", paths.len());
            if let Err(e) = shell.restore(paths, fit) {
                ack.ok = false;
                ack.error = e;
            }
        }
        WallpaperActionKind::Notify { title, body } => {
            shell.notify(title, body);
        }
    }
    ack
}

// ===========================================================================
// Tray menu actions (run on the agent's loop, service is reached over IPC)
// ===========================================================================

async fn tray_generate(shell: &shell::Shell, quiet: bool) {
    let settings = match request_timeout(&Request::GetSettings, Duration::from_secs(10)).await {
        Ok(Response::Settings { settings }) => settings,
        Ok(_) => {
            shell.notify("Wallpaper AI", "Unexpected response from the service");
            return;
        }
        Err(e) => {
            shell.notify("Wallpaper AI", &format!("The background service is not reachable: {e}"));
            return;
        }
    };
    let prompt = if settings.prompt.trim().is_empty() {
        "a beautiful landscape wallpaper, highly detailed".to_string()
    } else {
        settings.prompt.clone()
    };
    let params = GenerationParams {
        prompt,
        negative_prompt: settings.negative_prompt.clone(),
        model_id: settings.default_model_id.clone(),
        width: settings.width,
        height: settings.height,
        steps: settings.steps,
        cfg_scale: settings.cfg_scale,
        seed: settings.seed,
        sampler: settings.sampler.clone(),
        scheduler: settings.scheduler.clone(),
        backend: if settings.backend == "auto" || settings.backend.is_empty() {
            None
        } else {
            Some(settings.backend.clone())
        },
        device: if settings.device.trim().is_empty() {
            None
        } else {
            Some(settings.device.clone())
        },
        // "Generate" follows the quiet-mode setting; "Generate quiet" always
        // requests quiet mode (the service still lifts it to full power while
        // the user is away or the desktop is locked, after all checks).
        quiet: if quiet { true } else { settings.quiet_mode },
        auto_apply: settings.apply_after_manual,
        source: "tray".into(),
        schedule_id: None,
        loras: settings.default_loras.clone(),
        fit_to_desktop: settings.auto_fit_desktop,
        allow_upscale: settings.upscale_to_desktop,
        target_width: 0,
        target_height: 0,
    };
    if let Err(e) = params.validate() {
        shell.notify("Wallpaper AI", &format!("Cannot start generation: {e}"));
        return;
    }
    match request_timeout(
        &Request::GenerateImage { params, priority: Some(0) },
        Duration::from_secs(15),
    )
    .await
    {
        // The live progress popup (with Cancel for quiet/background work) is
        // driven from the agent's next poll; no immediate "started" balloon.
        Ok(Response::Job { .. }) => {}
        Ok(Response::Error { message, .. }) => {
            shell.notify("Wallpaper AI", &format!("Cannot start generation: {message}"))
        }
        Ok(_) => shell.notify("Wallpaper AI", "Unexpected response from the service"),
        Err(e) => shell.notify("Wallpaper AI", &format!("Could not start generation: {e}")),
    }
}
