//! Synthetic native-toast probe used to verify the real Windows 11 toast UI.
//!
//! It never contacts the service, never submits a generation job and never
//! applies a wallpaper. It reuses the production `src/toast.rs` module with a
//! probe-only AUMID/protocol so the installed agent registration is untouched.
//!
//! A click on the toast's Cancel button launches this probe executable through
//! the registered probe protocol; handler mode appends the received URI to the
//! activation file.

#[path = "../src/toast.rs"]
mod toast;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use toast::{NativeToasts, ToastConfig};
use wallpaper_core::{GenerationParams, Job, JobStatus};

fn arg_value(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn probe_config(exe: &Path, activation_file: &Path) -> ToastConfig {
    let exe_s = exe.to_string_lossy().to_string();
    let act_s = activation_file.to_string_lossy().to_string();
    ToastConfig {
        aumid: "WallpaperAI.ToastProbe".into(),
        scheme: "wallpaperai-toastprobe".into(),
        display_name: "Wallpaper AI (toast probe)".into(),
        app_folder: "Wallpaper AI Toast Probe".into(),
        shortcut_name: "Wallpaper AI Toast Probe".into(),
        shortcut_target: exe_s.clone(),
        shortcut_icon: exe_s.clone(),
        handler_command: format!("\"{exe_s}\" --probe-activation \"{act_s}\" \"%1\""),
        tag: "wai-prog".into(),
        group: "wallpaperai-probe".into(),
        logo_uri: None,
    }
}

fn synthetic_job(mode: &str) -> Job {
    let queued = mode == "queued";
    let mut params = GenerationParams::default();
    params.prompt = "cyberpunk city at night, neon rain, ultra detailed, cinematic lighting".into();
    params.quiet = !queued;
    params.source = if queued {
        "schedule".into()
    } else {
        "tray".into()
    };
    Job {
        id: "probe-job-1".into(),
        status: if queued {
            JobStatus::Queued
        } else {
            JobStatus::Running
        },
        priority: 0,
        params,
        created_at: String::new(),
        started_at: None,
        finished_at: None,
        error: None,
        image_path: None,
        history_id: None,
        attempts: 1,
        stage: if queued {
            "queued".into()
        } else {
            "sampling".into()
        },
        progress_step: if queued { 0 } else { 7 },
        progress_total: if queued { 0 } else { 20 },
        elapsed_ms: if queued { 0 } else { 5300 },
        worker_pid: None,
        wait_reasons: Vec::new(),
        stage_before_pause: String::new(),
        resume_override: false,
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--probe-activation") {
        let file = args.get(i + 1).cloned().unwrap_or_default();
        let url = args.get(i + 2).cloned().unwrap_or_default();
        if let Some(parent) = Path::new(&file).parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&file)
            .expect("open activation file");
        writeln!(f, "ACTIVATED {url}").unwrap();
        println!("ACTIVATED {url}");
        return;
    }

    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new("debug"))
        .with_ansi(false)
        .with_writer(std::io::stdout)
        .init();

    let hold: u64 = arg_value(&args, "--hold")
        .and_then(|s| s.parse().ok())
        .unwrap_or(12_000);
    let mode = arg_value(&args, "--mode").unwrap_or_else(|| "quiet".into());
    let act_file = arg_value(&args, "--activation-out")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("wallpaperai_toast_probe_activation.txt"));
    let _ = std::fs::remove_file(&act_file);

    let exe = std::env::current_exe().expect("current_exe");
    let config = probe_config(&exe, &act_file);
    let mut toasts = NativeToasts::new(config);
    let mut job = synthetic_job(&mode);
    toasts.sync(Some(&job));
    println!("SHOWN mode={mode} job={}", job.id);

    let start = Instant::now();
    let mut cancelled = false;
    let mut step = job.progress_step;
    let mut elapsed = job.elapsed_ms;
    while start.elapsed() < Duration::from_millis(hold) {
        std::thread::sleep(Duration::from_millis(900));
        if !cancelled && act_file.is_file() {
            if let Ok(txt) = std::fs::read_to_string(&act_file) {
                if txt.contains("cancel") {
                    cancelled = true;
                    println!("CANCEL_ACTIVATED {}", txt.trim());
                    job.stage = "cancelling".into();
                    toasts.sync(Some(&job));
                    std::thread::sleep(Duration::from_millis(1200));
                    break;
                }
            }
        }
        if !cancelled && mode != "queued" {
            if step < 20 {
                step += 1;
                job.progress_step = step;
            }
            elapsed += 900;
            job.elapsed_ms = elapsed;
            toasts.sync(Some(&job));
        }
    }
    println!("PROBE_LOOP_END cancelled={cancelled}");
    toasts.sync(None);
    std::thread::sleep(Duration::from_millis(600));
    println!("HIDDEN");
}
