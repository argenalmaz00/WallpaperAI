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
//! as a real Windows 11 system toast (`Windows.UI.Notifications`) with live
//! progress and a Cancel button; ordinary foreground generation in the open
//! GUI stays silent. Toast actions are delivered back to this executable
//! through `--toast-action <uri>`.

mod icon;
mod shell;
mod toast;

use std::collections::VecDeque;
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

    // A clicked toast body/action starts this executable through the
    // registered `wallpaperai:` protocol. Handle it before the single-instance
    // mutex: the short-lived handler process talks to the service directly and
    // exits, while the resident agent keeps owning the tray/toasts.
    if let Some(uri) = arg_after(&args, "--toast-action") {
        let runtime = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(r) => r,
            Err(e) => {
                eprintln!("runtime error: {e}");
                std::process::exit(1);
            }
        };
        let code = runtime.block_on(handle_toast_action(&uri));
        std::process::exit(code);
    }

    // Installer helper: `--register-toast [<shortcut.lnk>]` registers the
    // per-user AUMID/protocol keys and writes (or stamps) the Start Menu
    // shortcut. It never contacts the service or starts generation.
    if let Some(i) = args.iter().position(|a| a == "--register-toast") {
        let shortcut = args
            .get(i + 1)
            .filter(|value| !value.starts_with("--"))
            .map(std::path::PathBuf::from);
        if let Err(e) = toast::register_current(shortcut.as_deref()) {
            tracing::error!("Toast registration failed: {e}");
            eprintln!("Toast registration failed: {e}");
            std::process::exit(1);
        }
        return;
    }

    // One agent per desktop session.
    if !once && !shell::acquire_single_instance() {
        tracing::info!("Another Wallpaper AI agent is already running in this session");
        return;
    }

    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(e) => {
            eprintln!("runtime error: {e}");
            std::process::exit(1);
        }
    };
    runtime.block_on(async move {
        let shell = shell::Shell::new();
        let exe = std::env::current_exe()
            .unwrap_or_else(|_| std::path::PathBuf::from("WallpaperAIUserAgent.exe"));
        let mut toasts = toast::NativeToasts::new(toast::ToastConfig::production(&exe));
        // Every executed action produces an ack; a poll batch can hold several
        // actions (Apply + ApplyLockScreen + completion Notify). Queue them all
        // so the Apply ack (which carries the previous wallpaper) is never lost.
        let mut pending_acks: VecDeque<AgentAck> = VecDeque::new();
        let mut poll_counter: u64 = 0;
        let mut monitors: Vec<MonitorInfo> = shell.enumerate_monitors();
        let mut last_monitor_refresh = std::time::Instant::now();
        let stop = Arc::new(AtomicBool::new(false));
        let session_id = shell::current_session_id();
        let user = std::env::var("USERNAME").unwrap_or_else(|_| "user".into());
        let mut exiting = false;
        tracing::info!(
            "Wallpaper AI user agent started (pid {})",
            std::process::id()
        );

        loop {
            // Tray click / menu handling. The tray window lives on this thread,
            // so pumping messages here keeps it interactive. The native toast
            // is owned by the Windows Shell and needs no custom window.
            shell::pump_messages();
            if let Some(action) = shell::take_tray_action() {
                match action {
                    shell::TrayAction::OpenGui => {
                        if !shell::signal_gui_show() {
                            if let Err(e) = shell::launch_gui() {
                                shell.notify(
                                    "Wallpaper AI",
                                    &format!("Could not open the app: {e}"),
                                );
                            }
                        }
                    }
                    shell::TrayAction::Generate => tray_generate(&shell, false).await,
                    shell::TrayAction::GenerateQuiet => tray_generate(&shell, true).await,
                    shell::TrayAction::Exit => {
                        tracing::info!(
                            "Exit selected in the tray menu; closing the client and agent"
                        );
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
            let ack = pending_acks.pop_front();
            let acks: Vec<AgentAck> = pending_acks.drain(..).collect();
            let poll = AgentPoll {
                user: user.clone(),
                session_id,
                monitors: monitors.clone(),
                ack,
                acks,
                ping_only: false,
                idle_secs: sysinfo::idle_seconds(),
                session_locked: sysinfo::session_locked(session_id).unwrap_or(false),
            };
            let req = Request::AgentPoll { poll };
            match request_timeout(&req, Duration::from_secs(10)).await {
                Ok(Response::AgentActions {
                    actions,
                    notification_job,
                    notification_language,
                    ..
                }) => {
                    if !notification_language.trim().is_empty() {
                        toasts.set_language(toast::ToastLang::from_code(&notification_language));
                    }
                    toasts.sync(notification_job.as_ref());
                    for action in actions {
                        let ack = run_action(&shell, &mut toasts, &action);
                        if once {
                            // In `--once` mode deliver the ack immediately.
                            let poll = AgentPoll {
                                user: user.clone(),
                                session_id,
                                monitors: monitors.clone(),
                                ack: Some(ack),
                                acks: Vec::new(),
                                ping_only: true,
                                idle_secs: sysinfo::idle_seconds(),
                                session_locked: sysinfo::session_locked(session_id)
                                    .unwrap_or(false),
                            };
                            let _ = request_timeout(
                                &Request::AgentPoll { poll },
                                Duration::from_secs(10),
                            )
                            .await;
                        } else {
                            pending_acks.push_back(ack);
                        }
                    }
                    poll_counter += 1;
                }
                Ok(Response::Error { message, .. }) => {
                    tracing::warn!("Service rejected agent poll: {message}");
                    toasts.sync(None);
                    sleep_pumping(Duration::from_millis(1500)).await;
                }
                Ok(_) => {
                    // Unexpected response; keep polling.
                }
                Err(e) => {
                    if poll_counter == 0 || poll_counter % 40 == 0 {
                        tracing::debug!("Waiting for the Wallpaper AI service: {e}");
                    }
                    toasts.sync(None);
                    sleep_pumping(Duration::from_millis(1200)).await;
                }
            }
            if once {
                break;
            }
            sleep_pumping(Duration::from_millis(700)).await;
            if stop.load(Ordering::SeqCst) {
                break;
            }
        }
        toasts.hide();
        shell.shutdown();
    });
}

fn arg_after(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

/// IPC request triggered by a toast activation; `None` for actions handled
/// locally (`Open`).
fn toast_action_request(action: &toast::ToastAction) -> Option<Request> {
    match action {
        toast::ToastAction::Open => None,
        toast::ToastAction::Cancel { job_id } => Some(Request::CancelGeneration {
            job_id: job_id.clone(),
        }),
        toast::ToastAction::Apply { job_id } => Some(Request::ApplyJobWallpaper {
            job_id: job_id.clone(),
        }),
        toast::ToastAction::Undo => Some(Request::RestorePreviousWallpaper),
    }
}

/// Delays between undo attempts while waiting for the agent's Apply ack to
/// record the previous wallpaper paths in the service (total ~2 s).
const UNDO_RETRY_DELAYS_MS: [u64; 4] = [250, 400, 600, 800];

/// Ask the service to restore the previous wallpaper. The toast can be clicked
/// before the agent's next poll delivers the Apply ack (which carries the
/// previous wallpaper paths), so a `no_previous` reply is retried briefly.
async fn undo_apply_from_toast() -> i32 {
    for (attempt, delay_ms) in std::iter::once(0u64)
        .chain(UNDO_RETRY_DELAYS_MS.iter().copied())
        .enumerate()
    {
        if delay_ms > 0 {
            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
        }
        match request_timeout(&Request::RestorePreviousWallpaper, Duration::from_secs(5)).await {
            Ok(Response::Ok) => {
                tracing::info!(
                    "Restore previous wallpaper requested from the Windows toast notification"
                );
                return 0;
            }
            Ok(Response::Error { code, message })
                if code == "no_previous" && attempt < UNDO_RETRY_DELAYS_MS.len() =>
            {
                tracing::debug!(
                    "Undo apply clicked before the previous wallpaper was recorded (attempt {}): {message}; retrying",
                    attempt + 1
                );
            }
            Ok(Response::Error { message, .. }) => {
                tracing::warn!("Undo apply request was rejected: {message}");
                return 1;
            }
            Ok(_) => {
                tracing::warn!("Unexpected response to undo apply request");
                return 2;
            }
            Err(e) => {
                tracing::warn!("Undo apply request failed: {e}");
                return 3;
            }
        }
    }
    tracing::warn!("Undo apply request failed: the service has no previous wallpaper recorded");
    1
}

/// Handle a click on the native toast body (`wallpaperai:open`), its Cancel
/// button (`wallpaperai:cancel/<job-id>`), Set wallpaper
/// (`wallpaperai:apply/<job-id>`) or Undo apply (`wallpaperai:undo`).
/// Returns the process exit code.
async fn handle_toast_action(uri: &str) -> i32 {
    let Some(action) = toast::parse_action(uri) else {
        tracing::warn!("Ignored unrecognized toast activation URI: {uri}");
        return 4;
    };
    if matches!(action, toast::ToastAction::Open) {
        if !shell::signal_gui_show() {
            if let Err(e) = shell::launch_gui() {
                tracing::warn!("Toast activation could not open the app: {e}");
                return 1;
            }
        }
        return 0;
    }
    match toast_action_request(&action) {
        Some(Request::CancelGeneration { job_id }) => {
            match request_timeout(
                &Request::CancelGeneration {
                    job_id: job_id.clone(),
                },
                Duration::from_secs(5),
            )
            .await
            {
                Ok(Response::Ok) => {
                    tracing::info!(
                        "Cancellation requested for job {job_id} from the Windows toast notification"
                    );
                    0
                }
                Ok(Response::Error { message, .. }) => {
                    tracing::warn!("Cancel request for job {job_id} was rejected: {message}");
                    1
                }
                Ok(_) => {
                    tracing::warn!("Unexpected response to cancel request for job {job_id}");
                    2
                }
                Err(e) => {
                    tracing::warn!("Cancel request for job {job_id} failed: {e}");
                    3
                }
            }
        }
        Some(Request::ApplyJobWallpaper { job_id }) => {
            match request_timeout(
                &Request::ApplyJobWallpaper {
                    job_id: job_id.clone(),
                },
                Duration::from_secs(5),
            )
            .await
            {
                Ok(Response::Ok) => {
                    tracing::info!(
                        "Apply wallpaper request for job {job_id} sent from the Windows toast notification"
                    );
                    0
                }
                Ok(Response::Error { message, .. }) => {
                    tracing::warn!("Apply wallpaper request for job {job_id} was rejected: {message}");
                    1
                }
                Ok(_) => {
                    tracing::warn!("Unexpected response to apply wallpaper request for job {job_id}");
                    2
                }
                Err(e) => {
                    tracing::warn!("Apply wallpaper request for job {job_id} failed: {e}");
                    3
                }
            }
        }
        Some(Request::RestorePreviousWallpaper) => undo_apply_from_toast().await,
        _ => {
            tracing::warn!("Ignored unrecognized toast activation URI: {uri}");
            4
        }
    }
}

/// Sleep while keeping the tray icon responsive (the native toast is driven by
/// the Shell and needs no message pump).
async fn sleep_pumping(total: Duration) {
    let mut left = total;
    while !left.is_zero() {
        let step = left.min(Duration::from_millis(50));
        tokio::time::sleep(step).await;
        left = left.saturating_sub(step);
        shell::pump_messages();
    }
}

fn run_action(
    shell: &shell::Shell,
    toasts: &mut toast::NativeToasts,
    action: &WallpaperAction,
) -> AgentAck {
    let mut ack = AgentAck {
        action_id: action.id.clone(),
        ok: true,
        error: String::new(),
        previous_paths: Default::default(),
        previous_fit: None,
    };
    match &action.kind {
        WallpaperActionKind::Apply {
            path,
            monitor_id,
            fit,
        } => {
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
        WallpaperActionKind::ApplyLockScreen { path } => {
            tracing::info!("Applying lock screen wallpaper {path}");
            if let Err(e) = shell::apply_lock_screen(path) {
                ack.ok = false;
                ack.error = e;
            }
        }
        WallpaperActionKind::Restore { paths, fit } => {
            tracing::info!(
                "Restoring previous wallpaper layout ({} entries)",
                paths.len()
            );
            if let Err(e) = shell.restore(paths, fit) {
                ack.ok = false;
                ack.error = e;
            }
        }
        WallpaperActionKind::Notify {
            title,
            body,
            image_path,
            undo_label,
            apply_label,
            apply_job_id,
        } => {
            let view = toast::CompletionToastView::new(
                title,
                body,
                image_path.as_deref(),
                undo_label.as_deref(),
                apply_label.as_deref(),
                apply_job_id.as_deref(),
            );
            if let Err(e) = toasts.show_completion(&view) {
                tracing::warn!(
                    "Native completion toast unavailable ({e}); falling back to the tray notification"
                );
                shell.notify(title, body);
            }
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
            shell.notify(
                "Wallpaper AI",
                &format!("The background service is not reachable: {e}"),
            );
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
        wallpaper_target: settings.wallpaper_target.clone(),
        source: "tray".into(),
        schedule_id: None,
        manual: false,
        loras: settings.default_loras.clone(),
        // The service merges the LoRAs bound to the resolved model.
        use_model_loras: true,
        // Tray generation follows the global VAE path / built-in VAE and the
        // default auto VAE decode mode.
        vae_path: None,
        vae_decode: Default::default(),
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
        &Request::GenerateImage {
            params,
            priority: Some(0),
        },
        Duration::from_secs(15),
    )
    .await
    {
        // The live progress toast (with Cancel for quiet/background work) is
        // driven from the agent's next poll; no immediate "started" balloon.
        Ok(Response::Job { .. }) => {}
        Ok(Response::Error { message, .. }) => shell.notify(
            "Wallpaper AI",
            &format!("Cannot start generation: {message}"),
        ),
        Ok(_) => shell.notify("Wallpaper AI", "Unexpected response from the service"),
        Err(e) => shell.notify("Wallpaper AI", &format!("Could not start generation: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toast_actions_map_to_service_requests() {
        assert!(toast_action_request(&toast::ToastAction::Open).is_none());
        assert!(matches!(
            toast_action_request(&toast::ToastAction::Cancel {
                job_id: "job-7".into()
            }),
            Some(Request::CancelGeneration { job_id }) if job_id == "job-7"
        ));
        assert!(matches!(
            toast_action_request(&toast::ToastAction::Undo),
            Some(Request::RestorePreviousWallpaper)
        ));
        // End-to-end: the undo button URI parses and routes to the restore request.
        let parsed = toast::parse_action("wallpaperai:undo").expect("undo URI");
        assert_eq!(parsed, toast::ToastAction::Undo);
        assert!(matches!(
            toast_action_request(&parsed),
            Some(Request::RestorePreviousWallpaper)
        ));
        // End-to-end: the "set wallpaper" button URI routes to ApplyJobWallpaper.
        assert!(matches!(
            toast_action_request(&toast::ToastAction::Apply {
                job_id: "job-8".into()
            }),
            Some(Request::ApplyJobWallpaper { job_id }) if job_id == "job-8"
        ));
        let parsed = toast::parse_action("wallpaperai:apply/job-8").expect("apply URI");
        assert_eq!(
            parsed,
            toast::ToastAction::Apply {
                job_id: "job-8".into()
            }
        );
        assert!(matches!(
            toast_action_request(&parsed),
            Some(Request::ApplyJobWallpaper { job_id }) if job_id == "job-8"
        ));
    }

    #[test]
    fn undo_retry_schedule_covers_agent_ack_delay() {
        let total: u64 = UNDO_RETRY_DELAYS_MS.iter().sum();
        assert_eq!(UNDO_RETRY_DELAYS_MS.len(), 4);
        assert!((1500..=3000).contains(&total), "total retry delay {total} ms");
    }
}
