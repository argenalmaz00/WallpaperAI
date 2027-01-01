<div align="center">

<img src="assets/wallpaperai-256.png" alt="Wallpaper AI logo" width="120">

<h1>Wallpaper AI</h1>

<p><strong>Private, local AI wallpaper generation for Windows — on demand, on a schedule, or quietly in the background.</strong></p>

[![Latest release](https://img.shields.io/github/v/release/argenalmaz00/WallpaperAI?style=flat-square&label=release&color=ff5c2b)](https://github.com/argenalmaz00/WallpaperAI/releases/latest)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-0078D4?style=flat-square&logo=windows11&logoColor=white)](#system-requirements)
[![Rust](https://img.shields.io/badge/Rust-1.92%2B-000000?style=flat-square&logo=rust&logoColor=white)](docs/BUILDING.md)
[![Tauri](https://img.shields.io/badge/Tauri-2%20%2B%20WebView2-24C8DB?style=flat-square&logo=tauri&logoColor=white)](https://v2.tauri.app/)
[![Backends](https://img.shields.io/badge/backends-CPU%20%7C%20Vulkan%20%7C%20CUDA-7557f0?style=flat-square)](#features)
[![License](https://img.shields.io/badge/license-MIT-2ea44f?style=flat-square)](#license)

[**Download for Windows**](https://github.com/argenalmaz00/WallpaperAI/releases/latest) · [**Screenshots**](#screenshots) · [**Features**](#features) · [**Build from source**](docs/BUILDING.md)

**English** · [Русский](README.ru.md)

</div>

---

**Wallpaper AI** is a native Windows application that turns text prompts into desktop wallpapers with Stable Diffusion models running **entirely on your own PC**. It pairs a day-to-day **Studio** with a persistent Windows service that owns the job queue, schedules, history and background generation — so your wallpaper can refresh itself while you work, idle or lock the computer.

There are no cloud APIs, no accounts, no telemetry, and no Python or Electron runtime. Once a model file is on disk, generation works offline.

## About

Wallpaper AI was built for people who want AI-generated wallpapers without sending their prompts or images to someone else's server, and without leaving a browser tab open to babysit a generation.

- **Private by design** — prompts, models and generated images stay on your computer. The only network features are optional and user-initiated: downloading model/LoRA files yourself, and checking GitHub Releases for updates.
- **Made for unattended use** — the background service runs independently of the window. Schedules can generate on a daily, weekly, seasonal, interval or idle trigger, apply the result automatically and rotate wallpapers from your history.
- **Respectful of your machine** — quiet mode, CPU core selection, a GPU VRAM cap, battery policy, run conditions and automatic preemption with pause/resume keep background generation from getting in the way.
- **In control when you want it** — LoRA adapters, VAE selection and decode modes, CPU / Vulkan / CUDA engines, seeds, samplers and exact sizes are all exposed in the Studio.

### How it works

| Component | Role |
| --- | --- |
| `WallpaperAI.exe` | Tauri 2 + WebView2 interface. |
| `WallpaperAIService.exe` | Windows service: job queue, scheduler, history and settings. |
| `WallpaperAIInferenceWorker.exe` | Loads `engines\<backend>\stable-diffusion.dll` and reports progress. |
| `WallpaperAIUserAgent.exe` | Tray menu, wallpaper and lock-screen apply, Windows notifications. |
| `wallpaper.db` + `settings.json` | SQLite database and JSON settings in `%ProgramData%\WallpaperAI`. |
| `engines\<backend>\` | `stable-diffusion.cpp` builds for CPU, Vulkan and CUDA. |

## Features

### Studio

- **Prompt & negative prompt** with live byte counters (up to 8000 bytes each) and `Ctrl+Enter` to generate.
- **Real pipeline progress** instead of a generic spinner: loading the model, preparing, sampling (`step X of Y`), tiling, VAE decode and saving — with elapsed time, ETA and a Cancel button.
- **Full parameter inspector**: model, LoRA adapters (up to 16 with individual weights), VAE override and decode mode, size presets (Desktop, 16:9, ultrawide, portrait, 1:1), custom sizes from 64 to 8192 px in multiples of 8, steps, CFG, seed (`-1` = random), sampler/scheduler, backend and device, quiet mode, desktop fit and optional Lanczos upscaling.
- **Result actions**: set as desktop wallpaper, set as lock-screen wallpaper, save a copy, copy image or prompt, open the file folder, view technical details, regenerate, or apply fit-to-desktop.
- **Metadata caption** under every preview: model, size, steps, CFG, sampler, seed and the backend that actually produced the image.

### Models, LoRA & VAE

- **Model library** with import of `.gguf` (recommended), `.safetensors` and `.ckpt` files. Models are copied into `%ProgramData%\WallpaperAI\models` (or registered in place), validated by actually loading them through the engine, and given a ready / unsupported / missing status. The first working model becomes the default.
- **LoRA adapters** imported and managed in Settings, bound to models globally or picked per generation in the Studio.
- **VAE control**: use the model's built-in VAE, the global VAE from settings, or a custom file for a single generation; choose **Auto**, **Tiled** or **Full** decode. Quiet jobs and large outputs are tiled automatically to stay within memory.

### History

- Gallery of every finished generation with **search by prompt**, **period and backend filters**, and adjustable card size.
- Full-screen viewer with prompt, negative prompt, generation parameters, duration, and actions: **Apply wallpaper**, **Set lock screen**, **Save image**, **Copy image**, **Use parameters in Studio**, **Delete**.
- Optional **wallpaper rotation** on a timer (1–43200 minutes), cycling through history images in order.

### Schedules & background automation

- Six trigger modes: **Once**, **Daily**, **Weekly**, **Seasonal** (first day of a season, with `Auto` following the effective season), **Interval** and **When idle**.
- Single prompt or a **random prompt list**, with per-schedule overrides for model, width/height, steps, seed, CFG, sampler, LoRA adapters and VAE. Empty fields inherit the global defaults.
- **Run conditions**: only when the PC is idle, only while the desktop is locked, maximum CPU load, maximum GPU load, minimum free RAM — all enabled checks must pass together.
- **Output options**: apply after generation and quiet mode.
- **Clear state**: next-run countdown, a spinner while the scheduled job is running, and concrete wait reasons when conditions are not met. **Run now** starts a manual job at normal priority, bypassing automatic conditions. Editing a schedule preserves its next run time and never interrupts an active generation.
- **Background behaviour**: idle/lock generation, an “away” timer that upgrades background jobs to full power under load checks, battery policy, automatic preemption with progress preserved and resume, and a **Continue** override for paused jobs that bypasses non-resource waits while still enforcing CPU/GPU/RAM limits.

### Activity & diagnostics

- **Overview**: service, worker, scheduler, desktop agent and user session state, power mode, detected devices, default model and job counters.
- **Resource monitors** for the whole system and Wallpaper AI's own processes (CPU, GPU, memory, disk).
- **Queue** with cancel, retry and remove actions; **Logs** tab with auto-scroll, copy and open-folder.
- **`wai-cli.exe`** diagnostic command-line client for scripting and troubleshooting over the same service pipe.

### Personalization & updates

- **Nine themes**: System, Light, Dark, Sepia, Rose, Slate, Forest, Ocean and Aurora, with live previews.
- **English and Russian** interface, live language switching, `Auto` language detection, command palette (`Ctrl+K`), custom titlebar, offline/reconnect banner and first-run setup wizard.
- **Tray icon and native Windows notifications** with a Cancel action for background generations, and close-to-tray behaviour.
- **User-initiated updates** from GitHub Releases: check, download with progress, cancel, delete the downloaded installer, and install. Installation is refused with a specific reason while a job is active, paused or queued, or while an enabled schedule is due within 10 minutes.

## Screenshots

<p align="center">
  <img src="docs/screenshots/main-window.png" width="900" alt="Wallpaper AI Studio with a generated mountain village wallpaper and parameter inspector">
</p>
<p align="center"><sub><b>Studio</b> — the main workspace with a freshly generated 1920×1080 wallpaper, prompt composer and live parameter inspector.</sub></p>

<p align="center">
  <img src="docs/screenshots/generation-progress.png" width="900" alt="Wallpaper AI generation in progress showing sampling step 3 of 12">
</p>
<p align="center"><sub><b>Generation in progress</b> — the real worker stage (sampling step 3 of 12), elapsed time, ETA, prompt and a Cancel button.</sub></p>

<p align="center">
  <img src="docs/screenshots/history.png" width="900" alt="Wallpaper AI History full-screen viewer with prompt details and actions">
</p>
<p align="center"><sub><b>History</b> — full-screen viewer with the prompt, negative prompt, generation parameters and one-click apply/save/reuse actions.</sub></p>

<p align="center">
  <img src="docs/screenshots/schedules.png" width="900" alt="Wallpaper AI schedule editor with daily trigger, prompt and schedule settings">
</p>
<p align="center"><sub><b>Schedules</b> — the editor for an automatic run: recurrence, prompt, generation overrides, run conditions and output options.</sub></p>

<p align="center">
  <img src="docs/screenshots/activity.png" width="900" alt="Wallpaper AI Activity page with service status, job counters and resource monitors">
</p>
<p align="center"><sub><b>Activity</b> — service, worker, scheduler, power mode and session status, job counters and live system/process monitors.</sub></p>

<p align="center">
  <img src="docs/screenshots/settings.png" width="900" alt="Wallpaper AI Settings Appearance page showing nine theme previews">
</p>
<p align="center"><sub><b>Settings → Appearance</b> — all nine built-in themes with instant previews and dark/light variants.</sub></p>

## System requirements

| | Requirement |
| --- | --- |
| **Operating system** | Windows 10 or Windows 11, 64-bit (x64) |
| **Runtime** | Microsoft Edge WebView2 Runtime — included in Windows 11 and up-to-date Windows 10; the installer can run the Evergreen bootstrapper if one is staged with the build |
| **Processor** | x64 CPU. A GPU is optional: a Vulkan-capable GPU/driver (NVIDIA, AMD, Intel) or an NVIDIA GPU with a working CUDA driver is strongly recommended for practical generation times |
| **Memory** | The chosen model plus activation buffers must fit in RAM (CPU) or VRAM (GPU). As an example, a single-file SD 1.x Q4 GGUF is about 1.5 GB before activations; larger models and resolutions need more |
| **Disk** | Space for the application, its engines and your own model files (models are not included) |
| **Session** | A signed-in interactive desktop session for GPU generation — GPU drivers may be unavailable to Windows session 0 |
| **Privileges** | Administrator rights are required to install or uninstall (Windows service + machine-level autostart entries). Day-to-day use does not require elevation |

## Installation

### From GitHub Releases

1. Open the [latest release](https://github.com/argenalmaz00/WallpaperAI/releases/latest) and download **`WallpaperAI-Setup.exe`** — or use the direct link: [`releases/latest/download/WallpaperAI-Setup.exe`](https://github.com/argenalmaz00/WallpaperAI/releases/latest/download/WallpaperAI-Setup.exe).
2. Run the installer and approve the administrator prompt. It installs to `C:\Program Files\WallpaperAI`, registers and starts the `WallpaperAIService` Windows service, creates the shared data folders, registers the tray agent and background autostart for every user and creates a Start Menu shortcut (desktop icon optional).
3. Launch **Wallpaper AI** from the Start menu.
4. On first launch, the setup wizard offers three steps: language, model and default generation settings. Import a `.gguf`, `.safetensors` or `.ckpt` file — it is copied to `C:\ProgramData\WallpaperAI\models` and validated by loading it with the inference engine. The first working model becomes the default.
5. Open **Studio**, write a prompt and press **Generate** (`Ctrl+Enter`).

> **Models are not bundled or downloaded automatically.** Wallpaper AI ships without model weights; you provide your own compatible Stable Diffusion checkpoint or GGUF file. If you have no model yet, download one separately and import it through the wizard or **Settings → Models**.

### Updating

Open **Settings → About → Updates**. The app checks the repository's published GitHub Releases, shows the release notes when a newer stable version exists, and downloads `WallpaperAI-Setup.exe` only when you ask. The installer is verified (size, PE header, and SHA-256 against GitHub's digest when available) before installation. Setup is blocked while a job is running, paused or queued, or while an enabled schedule is due within 10 minutes.

### Uninstalling

Open **Settings → Apps → Installed apps → Wallpaper AI → Uninstall**. The uninstaller removes the program, the service, the Windows Event Log source and autostart entries. Your data in `%ProgramData%\WallpaperAI` and generated wallpapers in `Pictures\Wallpaper AI` are kept.

### Scripted install (from a source build)

After [building from source](docs/BUILDING.md), an administrator PowerShell can install the staged build without Inno Setup:

```powershell
.\scripts\install-app.ps1
.\scripts\uninstall-app.ps1   # to remove it
```

The script copies `dist\WallpaperAI` to `C:\Program Files\WallpaperAI`, registers the service, shortcuts and autostart entries, and never copies or downloads models.

## Known limitations

- **Windows only** — Windows 10/11 x64; there is no Linux or macOS build.
- **Models are user-supplied** — Wallpaper AI does not bundle or auto-download model weights. Compatibility depends on the pinned `stable-diffusion.cpp` engine; single-file SD 1.x GGUF models are the best-tested path, and some checkpoints may be reported as unsupported.
- **CPU generation is slow** — CPU works for every installation, but practical generation times require a Vulkan or CUDA GPU. The model and activation buffers must fit in available RAM/VRAM.
- **GPU backends** — Vulkan needs a Vulkan-capable driver. The CUDA engine is built and shipped, but real CUDA kernel execution could not be exercised on the maintainer's virtualized build machine because the CUDA driver failed to initialize there; only the probe-and-fallback path (Vulkan → CPU) was verified on that machine. On a normal NVIDIA system the engine is selected directly when the probe reports a CUDA device. Explicit `Vulkan`/`CUDA` selection fails when the engine or device is missing instead of falling back; `Auto` probes devices in the signed-in user session and records the backend that actually ran.
- **Interactive session required for GPU** — with no signed-in desktop user, GPU jobs fail with a clear message rather than silently running on CPU.
- **Weather is not implemented yet** — the Weather page is a “coming soon” placeholder with no forecast or weather-scene features.
- **Localization scope** — the app UI is available in English and Russian (`Auto` follows the Windows display language). Tray menus, native toasts, logs, CLI and the installer are English/system.
- **History handoff** — “Use parameters in Studio” restores prompt, negative prompt, model, size, steps, CFG, seed, sampler and backend, but not per-generation VAE, LoRA or scheduler selections.
- **Updates** — the in-app updater is user-initiated only and sees published, stable (non-draft, non-prerelease) GitHub Releases with a numeric tag and an attached `WallpaperAI-Setup.exe`.
- **No cloud or remote access** — there is no account, sync or remote queue; the optional HTTP API is disabled in this build.

## License

Wallpaper AI is **free and open-source software** released under the **MIT License**, as declared in the workspace [`Cargo.toml`](Cargo.toml).

---

<sub>Documentation: [Architecture](docs/ARCHITECTURE.md) · [Build from source](docs/BUILDING.md) · [Service](docs/SERVICE.md) · [IPC protocol](docs/IPC_PROTOCOL.md) · [Model support](docs/MODEL_SUPPORT.md) · [Testing](docs/TESTING.md) · [Limitations](docs/LIMITATIONS.md)</sub>
