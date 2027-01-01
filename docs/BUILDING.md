# Build from source

**English** · [Русский](BUILDING.ru.md)

This guide covers building Wallpaper AI from source on Windows. For an overview of the app, see the [README](../README.md).

## Prerequisites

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

## 1. Clone the repository and fetch the pinned engine source

```powershell
git clone https://github.com/argenalmaz00/WallpaperAI.git
cd WallpaperAI

git clone https://github.com/leejet/stable-diffusion.cpp inference/stable-diffusion.cpp
git -C inference/stable-diffusion.cpp checkout 4aaf34b9868d73d60405e241e1f448428e38f941
```

`inference/` is git-ignored and contains the pinned upstream source used to build the engines.

## 2. Build and stage the inference engines

```powershell
# CPU is required; add cuda and/or vulkan if the matching SDKs are installed.
.\scripts\build_engine.ps1 -Backends cpu,cuda,vulkan -Jobs 2
```

A CPU-only build is simply `.\scripts\build_engine.ps1 -Backends cpu -Jobs 2`. Staged engines appear in `engines\cpu`, `engines\vulkan` and `engines\cuda` (`stable-diffusion.dll`, `sd-cli.exe`, `sd-server.exe`, `vocab_data\`). The CUDA build can be memory-hungry; see [docs/BUILD.md](BUILD.md) for `WAI_CUDA_CUTLASS`, `WAI_CUDA_ARCHITECTURES` and low-memory tips.

## 3. Build the workspace and package

```powershell
# Low-memory machines: avoid parallel rustc/LTO links being killed.
$env:CARGO_BUILD_JOBS = '1'

# Reuses the staged engines; drop -SkipTests to also run unit tests and the smoke test.
.\scripts\build.ps1 -Backends cpu,cuda,vulkan -SkipEngine -SkipTests
```

The build script checks the toolchain, runs the Rust workspace build, stages the app into `dist\WallpaperAI\` and compiles `installer\WallpaperAI.iss` into `dist\WallpaperAI-Setup.exe` when Inno Setup is available. Useful switches: `-SkipInstaller`, `-SkipTests`, `-SkipSmoke`, `-DebugBuild`.

Invoke the script directly from PowerShell (`& .\scripts\build.ps1 -Backends cpu,cuda,vulkan ...`); passing a comma-separated list through `powershell -File` is parsed as a single string.

## 4. Test

```powershell
cargo test --workspace -j 1
node scripts\check-themes.mjs
```

- `tests\smoke.ps1 -Profile release` runs an isolated end-to-end release smoke test; it needs a staged engine and a compatible model file.
- Theme checks validate palettes, previews, contrast and EN/RU theme names across the UI.

## 5. Raw Cargo build (without the packaging script)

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

## Build outputs

| Path | Contents |
| --- | --- |
| `dist\WallpaperAI\` | Staged app: four executables, `tools\wai-cli.exe`, `engines\<backend>\`, `README.md`, optional WebView2 bootstrapper |
| `dist\WallpaperAI-Setup.exe` | Installer (when Inno Setup is available) |
| `target\release\` | Raw Cargo binaries |
| `engines\<backend>\` | Staged inference engines |
