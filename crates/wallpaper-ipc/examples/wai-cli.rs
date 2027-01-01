//! Small command-line client for the Wallpaper AI control pipe.
//!
//! Used for development, diagnostics and automated tests of the background
//! service without the GUI:
//!   wai-cli ping | status | settings | models | devices | jobs | history [text]
//!           schedules | logs [n] | metrics | monitors | loras
//!           generate <prompt> [--width N] [--height N] [--steps N] [--cfg F]
//!                    [--seed N] [--sampler S] [--backend B] [--device D]
//!                    [--negative T] [--model ID] [--lora ID[:W] ...]
//!                    [--fit [--upscale] [--target-width N --target-height N]]
//!                    [--vae PATH] [--vae-decode auto|tiled|full]
//!                    [--quiet] [--apply]
//!           cancel [job_id] | retry <job_id> | remove-job <job_id>
//!           apply <path> | restore | pause <true|false>
//!           import-model <path> [--in-place] | probe-model <model_id> | remove-model <id>
//!           import-lora <path> [--in-place] | remove-lora <id>
//!           set-model-loras <model_id> [lora_id[:weight] ...]
//!           create-schedule <file.json> | update-schedule <file.json>
//!           run-schedule <id> | delete-schedule <id> | delete-history <id>
//!           restart-worker | raw <request.json>

use std::time::Duration;
use wallpaper_core::*;
use wallpaper_ipc::{request_timeout, Request, Response};

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("usage: wai-cli <command> [args...]  (see source for the command list)");
        std::process::exit(2);
    }
    let flag = |name: &str| -> Option<String> {
        args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
    };
    let has = |name: &str| args.iter().any(|a| a == name);

    let req = match args[0].as_str() {
        "ping" => Request::Ping,
        "status" => Request::GetStatus,
        "settings" => Request::GetSettings,
        "models" => Request::GetModels,
        "devices" => Request::GetDevices,
        "jobs" => Request::GetJobs { limit: flag("--limit").and_then(|v| v.parse().ok()).or(Some(50)) },
        "history" => Request::GetHistory {
            query: HistoryQuery {
                text: args.get(1).filter(|a| !a.starts_with("--")).cloned().unwrap_or_default(),
                limit: 200,
                offset: 0,
            },
        },
        "schedules" => Request::GetSchedules,
        "logs" => Request::GetLogs { lines: flag("--lines").and_then(|v| v.parse().ok()).or(Some(80)) },
        "metrics" => Request::GetSystemMetrics,
        "monitors" => Request::GetMonitors,
        "loras" => Request::GetLoras,
        "import-lora" => Request::ImportLora {
            path: args.get(1).cloned().unwrap_or_default(),
            copy_to_library: !has("--in-place"),
        },
        "remove-lora" => Request::RemoveLora { lora_id: args.get(1).cloned().unwrap_or_default() },
        // `set-model-loras <model_id> [lora_id[:weight] ...]` — no adapters clears the bindings.
        "set-model-loras" => {
            let model_id = args.get(1).cloned().unwrap_or_default();
            let loras = args
                .iter()
                .skip(2)
                .filter(|a| !a.starts_with("--"))
                .map(|raw| match raw.rsplit_once(':') {
                    Some((id, w)) if w.parse::<f32>().is_ok() => {
                        LoraRef::new(id.to_string(), w.parse::<f32>().unwrap())
                    }
                    _ => LoraRef::new(raw.clone(), 1.0),
                })
                .collect();
            Request::SetModelLoras { model_id, loras }
        }
        "create-schedule" => Request::CreateSchedule { schedule: read_schedule_file(&args) },
        "update-schedule" => Request::UpdateSchedule { schedule: read_schedule_file(&args) },
        "generate" => {
            let prompt = args
                .get(1)
                .filter(|a| !a.starts_with("--"))
                .cloned()
                .unwrap_or_default();
            let get = |n: &str| -> Option<String> { flag(n) };
            let mut loras: Vec<LoraRef> = Vec::new();
            let mut i = 0;
            while i + 1 < args.len() {
                if args[i] == "--lora" {
                    let raw = &args[i + 1];
                    let (target, weight) = match raw.rsplit_once(':') {
                        Some((t, w)) if w.parse::<f32>().is_ok() => (t.to_string(), w.parse::<f32>().unwrap()),
                        _ => (raw.clone(), 1.0),
                    };
                    let looks_like_path = target.contains('/') || target.contains('\\') || target.ends_with(".safetensors") || target.ends_with(".ckpt") || target.ends_with(".pt");
                    loras.push(LoraRef {
                        lora_id: if looks_like_path { String::new() } else { target.clone() },
                        path: if looks_like_path { target } else { String::new() },
                        weight,
                    });
                }
                i += 1;
            }
            let mut params = GenerationParams {
                prompt,
                negative_prompt: get("--negative").unwrap_or_default(),
                model_id: get("--model").unwrap_or_default(),
                width: get("--width").and_then(|v| v.parse().ok()).unwrap_or(512),
                height: get("--height").and_then(|v| v.parse().ok()).unwrap_or(512),
                steps: get("--steps").and_then(|v| v.parse().ok()).unwrap_or(20),
                cfg_scale: get("--cfg").and_then(|v| v.parse().ok()).unwrap_or(7.0),
                seed: get("--seed").and_then(|v| v.parse().ok()).unwrap_or(-1),
                sampler: get("--sampler").unwrap_or_else(|| "auto".into()),
                scheduler: get("--scheduler").unwrap_or_else(|| "auto".into()),
                backend: get("--backend"),
                device: get("--device"),
                quiet: has("--quiet"),
                auto_apply: has("--apply"),
                wallpaper_target: get("--wallpaper-target").unwrap_or_default(),
                source: "cli".into(),
                schedule_id: None,
                manual: false,
                loras,
                // `--model-loras` inherits the LoRAs bound to the selected model.
                use_model_loras: has("--model-loras"),
                vae_path: get("--vae"),
                vae_decode: get("--vae-decode")
                    .and_then(|v| VaeDecodeMode::parse(&v))
                    .unwrap_or_default(),
                fit_to_desktop: has("--fit"),
                allow_upscale: has("--upscale"),
                target_width: get("--target-width").and_then(|v| v.parse().ok()).unwrap_or(0),
                target_height: get("--target-height").and_then(|v| v.parse().ok()).unwrap_or(0),
            };
            if params.negative_prompt.is_empty() {
                params.negative_prompt = "blurry, distorted, low quality".into();
            }
            Request::GenerateImage { params, priority: Some(0) }
        }
        "cancel" => Request::CancelGeneration { job_id: args.get(1).cloned().unwrap_or_default() },
        "retry" => Request::RetryJob { job_id: args.get(1).cloned().unwrap_or_default() },
        "remove-job" => Request::RemoveJob { job_id: args.get(1).cloned().unwrap_or_default() },
        "apply" => Request::ApplyWallpaper {
            path: args.get(1).cloned().unwrap_or_default(),
            fit: flag("--fit"),
            monitor_id: flag("--monitor"),
            target: flag("--target"),
        },
        "restore" => Request::RestorePreviousWallpaper,
        "pause" => Request::PauseScheduling { paused: args.get(1).map(|v| v == "true").unwrap_or(true) },
        "import-model" => Request::ImportModel {
            path: args.get(1).cloned().unwrap_or_default(),
            copy_to_library: !has("--in-place"),
        },
        "probe-model" => Request::ProbeModel { model_id: args.get(1).cloned().unwrap_or_default() },
        "remove-model" => Request::RemoveModel {
            model_id: args.get(1).cloned().unwrap_or_default(),
            delete_loras: has("--delete-loras"),
        },
        "run-schedule" => Request::RunScheduleNow { id: args.get(1).cloned().unwrap_or_default() },
        "delete-schedule" => Request::DeleteSchedule { id: args.get(1).cloned().unwrap_or_default() },
        "delete-history" => Request::DeleteHistory {
            id: args.get(1).cloned().unwrap_or_default(),
            delete_file: has("--delete-file"),
        },
        "restart-worker" => Request::RestartWorker,
        "raw" => {
            let path = args.get(1).cloned().unwrap_or_default();
            let text = std::fs::read_to_string(&path).unwrap_or_else(|e| {
                eprintln!("cannot read {path}: {e}");
                std::process::exit(2);
            });
            serde_json::from_str::<Request>(&text).unwrap_or_else(|e| {
                eprintln!("invalid request JSON: {e}");
                std::process::exit(2);
            })
        }
        other => {
            eprintln!("unknown command: {other}");
            std::process::exit(2);
        }
    };

    let timeout = match &args[0] {
        c if c == "import-model" || c == "probe-model" || c == "raw" || c == "import-lora" => {
            Duration::from_secs(900)
        }
        _ => Duration::from_secs(40),
    };
    match request_timeout(&req, timeout).await {
        Ok(resp) => print_response(resp),
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    }
}

fn read_schedule_file(args: &[String]) -> Schedule {
    let path = args.get(1).cloned().unwrap_or_default();
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        eprintln!("cannot read {path}: {e}");
        std::process::exit(2);
    });
    serde_json::from_str::<Schedule>(&text).unwrap_or_else(|e| {
        eprintln!("invalid schedule JSON: {e}");
        std::process::exit(2);
    })
}

fn print_response(resp: Response) {
    // Ping gets a compact one-line answer; everything else is pretty JSON.
    match &resp {
        Response::Pong { version } => println!("pong {version}"),
        Response::Ok => println!("ok"),
        _ => println!("{}", serde_json::to_string_pretty(&resp).unwrap_or_default()),
    }
}
