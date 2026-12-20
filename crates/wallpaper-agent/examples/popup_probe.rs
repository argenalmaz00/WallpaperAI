//! Developer probe for the quiet-generation notification popup.
//!
//! This example only feeds synthetic `Job` data to the real popup window: it
//! never contacts the service, never submits generation and never touches the
//! wallpaper. It is used to inspect/capture the popup layout and to exercise
//! the real Cancel button click path on a live desktop.
//!
//! Usage:
//!   cargo run -p wallpaper-agent --example popup_probe -- \
//!       --prompt "misty mountain lake" --step 7 --total 20 --elapsed 5300 --hold 6000

#[path = "../src/popup.rs"]
mod popup;

use std::time::{Duration, Instant};
use wallpaper_core::{GenerationParams, Job, JobStatus};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
};

fn arg(args: &[String], name: &str, default: &str) -> String {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1).cloned())
        .unwrap_or_else(|| default.to_string())
}

fn pump() {
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let prompt = arg(&args, "--prompt", "misty mountain lake at sunrise");
    let step: u32 = arg(&args, "--step", "7").parse().unwrap_or(7);
    let total: u32 = arg(&args, "--total", "20").parse().unwrap_or(20);
    let elapsed: u64 = arg(&args, "--elapsed", "5300").parse().unwrap_or(5300);
    let hold: u64 = arg(&args, "--hold", "8000").parse().unwrap_or(8000);
    let stage = arg(&args, "--stage", "sampling");
    let quiet = args.iter().any(|a| a == "--quiet");

    let mut params = GenerationParams::default();
    params.prompt = prompt;
    params.steps = total.max(1);
    params.source = "tray".into();
    params.quiet = quiet;
    let job = Job {
        id: "probe-job-1".into(),
        status: if stage == "queued" {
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
        stage,
        progress_step: step,
        progress_total: total,
        elapsed_ms: elapsed,
        worker_pid: None,
    };

    let popup = popup::NotificationPopup::new();
    popup.sync(Some(&job));
    // Pump once so the first paint is visible before external tooling looks.
    pump();

    let start = Instant::now();
    let mut cancelled = false;
    while start.elapsed() < Duration::from_millis(hold) {
        pump();
        if let Some(id) = popup.take_cancel_request() {
            println!("CANCEL_REQUEST {id}");
            use std::io::Write;
            let _ = std::io::stdout().flush();
            cancelled = true;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    popup.hide();
    if !cancelled {
        println!("NO_CANCEL_CLICK");
    }
}
