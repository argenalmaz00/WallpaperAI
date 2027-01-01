<div align="center">

<img src="assets/wallpaperai-256.png" alt="Wallpaper AI logo" width="120">

<h1>Wallpaper AI</h1>

<p><strong>Private, local AI wallpaper generation for Windows — on demand, on a schedule, or quietly in the background.</strong></p>

[![Latest release](https://img.shields.io/github/v/release/argenalmaz00/WallpaperAI?style=flat-square&label=release&color=ff5c2b)](https://github.com/argenalmaz00/WallpaperAI/releases/latest)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-0078D4?style=flat-square&logo=windows11&logoColor=white)](#system-requirements)
[![Rust](https://img.shields.io/badge/Rust-1.92%2B-000000?style=flat-square&logo=rust&logoColor=white)](#build-from-source)
[![Tauri](https://img.shields.io/badge/Tauri-2%20%2B%20WebView2-24C8DB?style=flat-square&logo=tauri&logoColor=white)](#tech-stack)
[![Backends](https://img.shields.io/badge/backends-CPU%20%7C%20Vulkan%20%7C%20CUDA-7557f0?style=flat-square)](#features)
[![License](https://img.shields.io/badge/license-MIT-2ea44f?style=flat-square)](#license)

[**Download for Windows**](https://github.com/argenalmaz00/WallpaperAI/releases/latest) · [**Screenshots**](#screenshots) · [**Features**](#features) · [**Build from source**](#build-from-source)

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
| `WallpaperAI.exe` | Tauri 2 + WebView2 desktop window. The interface is a static HTML/CSS/ES-module app embedded into the executable; it sends every request to the service over a named pipe. |
| `WallpaperAIService.exe` | Windows service `WallpaperAIService`. Owns the sequential job queue, scheduler, background/idle triggers, history, settings and resource rules. Runs whether or not the window is open. |
| `WallpaperAIInferenceWorker.exe` | Short-lived inference process that loads `engines\<backend>\stable-diffusion.dll` and streams stage/step progress back to the service. The service launches it in the active signed-in user session so GPU drivers can see the graphics device. |
| `WallpaperAIUserAgent.exe` | Per-user tray agent. Provides the tray menu, applies desktop/lock-screen wallpapers, shows native Windows notifications (including a working **Cancel** button) and is started at sign-in. |
| `wallpaper.db` + `settings.json` | SQLite database (history, jobs, schedules, models, LoRAs) and JSON settings stored in `%ProgramData%\WallpaperAI`. |
| `engines\<backend>\` | `stable-diffusion.cpp` builds for **CPU**, **Vulkan** and **CUDA**, including the tokenizer vocabulary and helper executables. |

Closing the GUI does not stop generation: the service keeps working in the background, and the next launch of the window simply reconnects.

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
- **Clear state**: next-run countdown, a progress ring while the scheduled job is running, and concrete wait reasons when conditions are not met. **Run now** starts a manual job at normal priority, bypassing automatic conditions. Editing a schedule preserves its next run time and never interrupts an active generation.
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

After [building from source](#build-from-source), an administrator PowerShell can install the staged build without Inno Setup:

```powershell
.\scripts\install-app.ps1
.\scripts\uninstall-app.ps1   # to remove it
```

The script copies `dist\WallpaperAI` to `C:\Program Files\WallpaperAI`, registers the service, shortcuts and autostart entries, and never copies or downloads models.

## Usage

### First steps

The setup wizard configures language, model and basic defaults. Everything can be changed later in **Settings**; if the service is unavailable, the window shows an offline banner and reconnects automatically.

### Generate a wallpaper in Studio

1. Choose a model in the **Model** section of the right-hand inspector.
2. Describe the scene in **Prompt**; open **Negative prompt** to list what to avoid.
3. Tune the result under **Parameters**:
   - **Size** — Desktop, 16:9, ultrawide, portrait or 1:1 presets, a custom size, or **Match desktop**. Sizes are 64–8192 px in multiples of 8.
   - **Generation** — steps, CFG scale and seed (`-1` picks a new random seed each run).
   - **Sampler** — sampler and scheduler.
   - **Engine** — `Auto`, `CPU`, `Vulkan` or `CUDA`, plus the device.
   - **LoRA** — attach up to 16 adapters and set each weight.
   - **VAE** — built-in VAE, the default from Settings, or a custom file; decode mode `Auto`, `Tiled` or `Full`.
   - **Desktop & more** — quiet mode, fit to desktop and optional Lanczos upscaling.
4. Press **Generate** (`Ctrl+Enter`). The stage panel shows the real pipeline stage and progress: loading, sampling (`step X of Y`), tiling, VAE decode and saving.
5. From the finished image you can **Set as wallpaper**, **Set lock screen**, **Save a copy**, copy the image or prompt, open the folder, inspect details, or regenerate.

Example prompt:

> A snowy mountain village at blue hour, warm glowing windows, aurora borealis above the peaks, cinematic lighting, ultra detailed, realistic photography

Negative prompt: `blurry, low quality, watermark, text`

### Automate with schedules

Open **Schedules → New schedule**:

1. Give the schedule a name and choose **When**: Once, Daily, Weekly, Seasonal, Interval or When idle.
2. Enter a prompt (or switch to **Random prompts** and build a list).
3. Optionally override model, size, steps, seed, CFG, sampler, LoRA and VAE for this schedule only.
4. Enable **Run conditions** if the run should wait for an idle or locked PC, or skip when CPU/GPU load is high or free RAM is low.
5. Choose output options — for example, apply the result as wallpaper and run in quiet mode — and click **Create schedule**.

The list then shows the next-run countdown. While the scheduled job is generating, the countdown is replaced by a progress ring. If the run is waiting for conditions, the concrete reason is displayed. **Run now** starts the job immediately as a normal-priority manual job, bypassing automatic conditions. Editing and saving a schedule leaves the current timer and any active generation untouched. The global **Pause** button suspends automatic runs without deleting schedules.

### Background generation and the tray

- Closing the window keeps Wallpaper AI running in the tray; the service executes the job, so generation continues even without the window open.
- **Tray menu** (right-click the icon): **Generate**, **Generate quiet** and **Exit**. **Generate** uses your current defaults; **Generate quiet** forces quiet mode.
- **Notifications**: background and quiet jobs show native Windows toast progress with a **Cancel** button; clicking the notification opens the app.
- **Quiet mode** limits the worker to selected CPU cores, lowers its priority, tiles large images, caps GPU VRAM and respects a memory budget. When you go away or lock the PC, background jobs can be upgraded to full power — still subject to resource checks.
- **Preemption**: background, scheduled and quiet jobs can pause automatically when the PC becomes busy (user activity, CPU/GPU load thresholds, low RAM) and resume from saved progress afterwards. Manual Studio generations are never preempted.
- **Continue**: a paused job shows its wait reason and a **Continue** button. Continuing overrides non-resource waits (user activity, scheduler pause, battery), while CPU/GPU and RAM limits remain enforced — if it is still unsafe, the app explains why.

### History, rotation and reuse

**History** lists all completed generations. Search by prompt, filter by period or backend, open an image in the full-screen viewer, and use **Use parameters in Studio** to send its prompt, model, size, steps, CFG, seed, sampler and backend back to the composer. Enable **Settings → Wallpaper → Rotation** to change the desktop wallpaper to the next history image on a timer.

### Activity, logs and CLI

**Activity** reports service, worker, scheduler, agent and session state, job counters, live CPU/GPU/RAM/disk monitors, the queue and the service log. The installed CLI talks to the same named pipe:

```powershell
& "C:\Program Files\WallpaperAI\tools\wai-cli.exe" status
& "C:\Program Files\WallpaperAI\tools\wai-cli.exe" jobs
& "C:\Program Files\WallpaperAI\tools\wai-cli.exe" generate "a misty pine forest at dawn" --steps 20 --backend vulkan
```

### Where your data lives

| What | Location |
| --- | --- |
| Application, engines, CLI tools | `C:\Program Files\WallpaperAI` |
| Models / LoRA adapters | `C:\ProgramData\WallpaperAI\models` / `...\loras` |
| History, jobs, schedules, model records | `C:\ProgramData\WallpaperAI\wallpaper.db` (SQLite) |
| Settings | `C:\ProgramData\WallpaperAI\settings.json` |
| Service log | `C:\ProgramData\WallpaperAI\logs\service.log` and Windows Event Log → Application → `WallpaperAIService` |
| Generated wallpapers | `C:\Users\<you>\Pictures\Wallpaper AI` |
| Downloaded updates | `C:\ProgramData\WallpaperAI\updates` |

The shared data root can be overridden with the `WALLPAPER_AI_DATA_DIR` environment variable. Data from the older `%LocalAppData%\WallpaperAI` location is migrated automatically on first launch.

## Build from source

### Prerequisites

| Tool | Needed for |
| --- | --- |
| Windows 10/11 x64, PowerShell 5.1+ | Everything |
| Rust stable **1.92+** with the MSVC toolchain (via `rustup`) | Workspace, service, GUI, agent, worker, CLI |
| Visual Studio 2022 Build Tools — “Desktop development with C++” (MSVC, CMake, Ninja) | Building the C++ inference engines |
| Python 3 | Build-time only: generates tokenizer asset data for the engine |
| [Inno Setup 6](https://jrsoftware.org/isinfo.php) (`ISCC.exe`) | Optional: compiling `WallpaperAI-Setup.exe` |
| NVIDIA CUDA Toolkit | Optional: building the CUDA engine |
| Vulkan SDK | Optional: building the Vulkan engine |
| Microsoft Edge WebView2 Runtime | Runtime dependency (already present on Windows 11 / updated Windows 10) |

No Node.js, npm, Tauri CLI or frontend bundler is required — the web UI is static files embedded into the executable by Cargo.

### 1. Clone the repository and fetch the pinned engine source

```powershell
git clone https://github.com/argenalmaz00/WallpaperAI.git
cd WallpaperAI

git clone https://github.com/leejet/stable-diffusion.cpp inference/stable-diffusion.cpp
git -C inference/stable-diffusion.cpp checkout 4aaf34b9868d73d60405e241e1f448428e38f941
```

`inference/` is git-ignored and contains the pinned upstream source used to build the engines.

### 2. Build and stage the inference engines

```powershell
# CPU is required; add cuda and/or vulkan if the matching SDKs are installed.
.\scripts\build_engine.ps1 -Backends cpu,cuda,vulkan -Jobs 2
```

A CPU-only build is simply `.\scripts\build_engine.ps1 -Backends cpu -Jobs 2`. Staged engines appear in `engines\cpu`, `engines\vulkan` and `engines\cuda` (`stable-diffusion.dll`, `sd-cli.exe`, `sd-server.exe`, `vocab_data\`). The CUDA build can be memory-hungry; see [docs/BUILD.md](docs/BUILD.md) for `WAI_CUDA_CUTLASS`, `WAI_CUDA_ARCHITECTURES` and low-memory tips.

### 3. Build the workspace and package

```powershell
# Low-memory machines: avoid parallel rustc/LTO links being killed.
$env:CARGO_BUILD_JOBS = '1'

# Reuses the staged engines; drop -SkipTests to also run unit tests and the smoke test.
.\scripts\build.ps1 -Backends cpu,cuda,vulkan -SkipEngine -SkipTests
```

The build script checks the toolchain, runs the Rust workspace build, stages the app into `dist\WallpaperAI\`, compiles `installer\WallpaperAI.iss` into `dist\WallpaperAI-Setup.exe` (when Inno Setup is available) and signs the binaries when a code-signing certificate is configured. Useful switches: `-SkipSign`, `-SkipInstaller`, `-SkipTests`, `-SkipSmoke`, `-DebugBuild`.

Invoke the script directly from PowerShell (`& .\scripts\build.ps1 -Backends cpu,cuda,vulkan ...`); passing a comma-separated list through `powershell -File` is parsed as a single string.

### 4. Test

```powershell
cargo test --workspace -j 1
node scripts\check-themes.mjs
```

- `tests\smoke.ps1 -Profile release` runs an isolated end-to-end release smoke test; it needs a staged engine and a compatible model file.
- Theme checks validate palettes, previews, contrast and EN/RU theme names across the UI.

### 5. Raw Cargo build (without the packaging script)

```powershell
cargo build --release --workspace
cargo build --release -p wallpaper-ipc --example wai-cli
```

Executables land in `target\release\`: `WallpaperAI.exe`, `WallpaperAIService.exe`, `WallpaperAIUserAgent.exe`, `WallpaperAIInferenceWorker.exe` and `examples\wai-cli.exe`. To run them without installing, point the service at the repository root (so it can find `engines\`) and optionally at an isolated data folder:

```powershell
$env:WALLPAPER_AI_HOME = (Get-Location).Path
$env:WALLPAPER_AI_DATA_DIR = Join-Path (Get-Location) "build\dev-data"
.\target\release\WallpaperAIService.exe --console   # foreground service
.\target\release\WallpaperAI.exe
```

Import a model into that data folder (Settings → Models, or `wai-cli import-model <path>`).

### Build outputs

| Path | Contents |
| --- | --- |
| `dist\WallpaperAI\` | Staged app: four executables, `tools\wai-cli.exe`, `engines\<backend>\`, `README.md`, optional WebView2 bootstrapper |
| `dist\WallpaperAI-Setup.exe` | Signed installer (when Inno Setup is available) |
| `target\release\` | Raw Cargo binaries |
| `engines\<backend>\` | Staged inference engines |

### Signing and verification

Release builds are Authenticode-signed (SHA-256 with an RFC 3161 timestamp) when a certificate is available, and can be verified afterwards:

```powershell
.\scripts\sign.ps1 -VerifyOnly -Dist
.\scripts\sign.ps1 -VerifyOnly -Installer
```

The signing scripts accept a certificate thumbprint, a PFX file or a local certificate created by `scripts\create-signing-cert.ps1` (for development only). See [docs/SIGNING.md](docs/SIGNING.md). Never commit certificates or private keys.

## Tech stack

| Layer | Technology |
| --- | --- |
| Desktop UI | Tauri 2, Microsoft Edge WebView2, vanilla HTML / CSS / ES modules (no framework, bundler or Node runtime), strict self-only CSP |
| Core & service | Rust 2021 (7-crate Cargo workspace), Tokio, Serde, `rusqlite` with bundled SQLite, `windows` / `windows-service`, `libloading` FFI |
| Inference | `stable-diffusion.cpp` compiled as `stable-diffusion.dll` for CPU (ggml), Vulkan and CUDA; isolated worker process; ggml/ggml-cuda/ggml-vulkan backends |
| Image processing | Rust `image` crate (PNG/JPEG), Lanczos3 desktop-fit and tiling logic |
| Automation | Windows service, WTS session launching, native toast notifications, tray icon, autostart, Windows Event Log |
| Packaging | Inno Setup 6, PowerShell build/sign scripts, Authenticode + RFC 3161 timestamping |
| Tooling | Node.js only for `scripts/check-themes.mjs`; Python 3 only at build time for tokenizer assets; `cargo test` + PowerShell smoke test |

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

Wallpaper AI is released under the **MIT License**, as declared in the workspace [`Cargo.toml`](Cargo.toml).

---

<sub>Documentation: [Architecture](docs/ARCHITECTURE.md) · [Building](docs/BUILD.md) · [Service](docs/SERVICE.md) · [IPC protocol](docs/IPC_PROTOCOL.md) · [Model support](docs/MODEL_SUPPORT.md) · [Testing](docs/TESTING.md) · [Signing](docs/SIGNING.md) · [Limitations](docs/LIMITATIONS.md)</sub>
