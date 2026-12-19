//! `WallpaperAIInferenceWorker.exe`
//!
//! Runs one image-generation engine build in a separate process so a backend
//! crash or an out-of-memory condition can never take the service or the GUI
//! down with it. Communication is JSON lines over stdin/stdout.
//!
//! Modes:
//!   `--stdio` (default)  worker mode used by the service
//!   `--probe <model>`    load a model once, print a JSON result, exit
//!   `--version`          print version information

use std::path::PathBuf;
use wallpaper_core::GenerationParams;

fn main() {
    let args: Vec<String> = std::env::args().collect();

    let log_level = std::env::var("WALLPAPER_AI_LOG").unwrap_or_else(|_| "info".to_string());
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(&log_level)),
        )
        .with_writer(std::io::stderr)
        .try_init();

    if args.iter().any(|a| a == "--version") {
        println!(
            "{{\"worker\":\"WallpaperAIInferenceWorker\",\"version\":\"{}\"}}",
            wallpaper_core::VERSION
        );
        return;
    }

    if let Some(pos) = args.iter().position(|a| a == "--probe-devices") {
        let engine_dir = args
            .get(pos + 1)
            .cloned()
            .or_else(|| arg_value(&args, "--engine-dir"))
            .unwrap_or_default();
        let backend = std::path::Path::new(&engine_dir)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("unknown")
            .to_string();
        match wallpaper_inference::probe_devices(std::path::Path::new(&engine_dir), &backend) {
            Ok(devices) => {
                println!(
                    "{}",
                    serde_json::to_string(&devices).unwrap_or_else(|_| "[]".into())
                );
            }
            Err(message) => {
                eprintln!("{message}");
                std::process::exit(1);
            }
        }
        return;
    }

    if let Some(pos) = args.iter().position(|a| a == "--probe") {
        let model = args.get(pos + 1).cloned().unwrap_or_default();
        let engine_dir = arg_value(&args, "--engine-dir").unwrap_or_default();
        let threads: u32 = arg_value(&args, "--threads")
            .and_then(|v| v.parse().ok())
            .unwrap_or(4);
        if model.is_empty() || engine_dir.is_empty() {
            eprintln!("usage: --probe <model.gguf> --engine-dir <dir> [--threads N] [--device NAME] [--vae path]");
            std::process::exit(2);
        }
        let backend = std::path::Path::new(&engine_dir)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("unknown")
            .to_string();
        let device = arg_value(&args, "--device");
        let vae = arg_value(&args, "--vae").unwrap_or_default();
        match wallpaper_inference::Engine::load(
            &PathBuf::from(&engine_dir),
            &backend,
            &PathBuf::from(&model),
            threads,
            true,
            false,
            device.as_deref(),
            &vae,
            None,
        ) {
            Ok(engine) => {
                let mut params = GenerationParams::default();
                params.prompt = "probe".into();
                println!(
                    "{{\"ok\":true,\"model_name\":{},\"backend\":{},\"threads\":{}}}",
                    serde_json::to_string(&engine.model_name).unwrap_or_default(),
                    serde_json::to_string(&engine.backend).unwrap_or_default(),
                    engine.threads
                );
            }
            Err(message) => {
                println!(
                    "{{\"ok\":false,\"message\":{}}}",
                    serde_json::to_string(&message).unwrap_or_default()
                );
                std::process::exit(1);
            }
        }
        return;
    }

    let code = wallpaper_inference::worker::run_stdio();
    std::process::exit(code);
}

fn arg_value(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}
