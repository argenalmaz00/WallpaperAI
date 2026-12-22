# Build and packaging

All commands are PowerShell 5.1+ from the repository root (`D:\opencode\WallpaperAI`).
No Python runtime is needed to run the product; Python is only used by
`scripts/gen_vocab_data.py` when the C++ engine is rebuilt from source.

## Prerequisites

Common:

- Windows 10/11 x64.
- Rust stable 1.92 or newer with the MSVC toolchain (`cargo`, `rustc`), e.g.
  via rustup (Tauri 2, used by the GUI, requires Rust 1.92+).
- Visual Studio 2022 Build Tools with "Desktop development with C++"
  (`cl.exe`, bundled CMake and Ninja). `scripts/msvc_env.bat` loads this
  environment; adjust the paths in that file if Visual Studio is installed
  elsewhere.
- Python 3 (build-time only; regenerating `build/vocab_data`).
- Microsoft Edge WebView2 Runtime (the GUI is a Tauri 2 app rendered in
  WebView2). It ships with Windows 11 and current Windows 10; the installer
  and `scripts\install-app.ps1` install it silently when missing if the
  Evergreen bootstrapper is staged as
  `installer\redist\MicrosoftEdgeWebView2Setup.exe`. No Node.js, bundler,
  CDN or Tauri CLI is needed for the GUI: its static frontend
  (`crates\wallpaper-gui\webui\`) is embedded by Cargo.
- Inno Setup 6 (`ISCC.exe`) — only to produce `dist/WallpaperAI-Setup.exe`
  (for example `choco install innosetup -y`). Without it the build and tests
  still run; installer compilation is skipped with a warning.

Backend-specific:

- CPU: nothing beyond the C++ Build Tools.
- CUDA: NVIDIA CUDA Toolkit (`nvcc`, `CUDA_PATH` set) for a local engine build.
  On the test machine CUDA Toolkit 12.9.1 is installed system-wide at
  `C:\Program Files\NVIDIA GPU Computing Toolkit\CUDA\v12.9` (`nvcc` 12.9.86,
  `CUDA_PATH`/`CUDA_PATH_V12_9` and `%CUDA_PATH%\bin` in the machine `PATH`);
  `engines\cuda` **was** built with it from the pinned revision
  (`scripts\build_engine.ps1 -Backends cuda`) and is shipped. The GPU driver in
  this Hyper-V GPU-PV guest still cannot initialize CUDA (`cuInit=2`, 0
  devices), so real CUDA kernel execution is NOT TESTED here and the service
  falls back to Vulkan when the CUDA engine exposes no device (see
  `docs\LIMITATIONS.md` and `docs\TEST_RESULTS.md` §13).
- Vulkan: Vulkan SDK (`VULKAN_SDK`, `glslc`, headers, `vulkan-1.lib`). The
  Vulkan engine **was** built with Vulkan SDK 1.4.370, MSVC, CMake/Ninja from
  the pinned revision and verified with real RTX 4060 GPU generation
  (`engines\vulkan`, see `docs\TEST_RESULTS.md` §9).

CUDA and Vulkan are optional; a CPU-only build never requires either toolkit.
The shipped installer contains `engines\cpu`, `engines\vulkan` and
`engines\cuda` (with the CUDA runtime DLLs next to `stable-diffusion.dll`).
`installer\WallpaperAI.iss` still includes `engines\cuda` / `engines\vulkan`
optionally (`skipifsourcedoesntexist`), so a source build without one of those
engines installs only what is staged. At runtime `auto` and an explicit `cuda`
selection use the CUDA engine when its device probe reports a CUDA device;
when the engine is absent or exposes no usable CUDA device, the service falls
back to `vulkan` (then `cpu`) and history records the backend that actually
ran.

## Engine sources and pinned revision

`inference/stable-diffusion.cpp` is pinned at commit
`4aaf34b9868d73d60405e241e1f448428e38f941` (tag `master-1260-4aaf34b`).
If the directory is missing, clone it and check out that revision:

```powershell
git clone https://github.com/leejet/stable-diffusion.cpp inference/stable-diffusion.cpp
git -C inference/stable-diffusion.cpp checkout 4aaf34b9868d73d60405e241e1f448428e38f941
```

Local modification: `src/tokenizers/vocab.cpp` is patched (see
`patches/vocab.cpp` and `patches/vocab.cpp.upstream`) to load tokenizer data at
runtime from `<engine dir>\vocab_data\*.bin`. This avoids MSVC `C1060`
(compiler out of heap space) on machines with limited RAM. Generate the data
files with:

```powershell
python scripts\gen_vocab_data.py inference\stable-diffusion.cpp build\vocab_data
```

`scripts/build_engine.ps1` stages these files into `engines\<backend>\vocab_data`
next to `stable-diffusion.dll`. The data must ship with every engine.

## Engine build

```powershell
# CPU + CUDA + Vulkan engines (what this delivery ships; Vulkan needs VULKAN_SDK,
# CUDA needs the CUDA Toolkit)
.\scripts\build_engine.ps1 -Backends cpu,cuda,vulkan -Jobs 2

# individual backends
.\scripts\build_engine.ps1 -Backends cuda -Jobs 2     # long clean build: 209 .cu files / ~625 ninja targets (167 .cu with WAI_CUDA_CUTLASS=0)
.\scripts\build_engine.ps1 -Backends vulkan -Jobs 2
.\scripts\build_engine.ps1 -Backends cpu -Jobs 2

# low-memory machine (8 GB): disable upstream CUTLASS/CuTe kernels, whose
# cute_attention.cu makes nvcc/cicc abort with "catastrophic error: out of memory"
$env:WAI_CUDA_CUTLASS = '0'
.\scripts\build_engine.ps1 -Backends cuda -Jobs 2

# rebuild the CUDA engine for other GPU architectures (default: Ada RTX 40xx + PTX)
$env:WAI_CUDA_ARCHITECTURES = '86-real;89-real;89-virtual'
.\scripts\build_engine.ps1 -Backends cuda -Jobs 2

# force a rebuild
.\scripts\build_engine.ps1 -Backends cpu -Jobs 2 -Force
```

The CUDA engine is configured with `-DSD_CUDA=ON -DGGML_CUDA_FA=ON`,
`-DCMAKE_CUDA_ARCHITECTURES` taken from `WAI_CUDA_ARCHITECTURES` (default
`89-real;89-virtual`: SASS for Ada / RTX 40xx plus forward-compatible PTX;
examples: `86-real;89-real` for RTX 30xx + 40xx, `75-real;80-real;86-real;89-real`)
and `-DCMAKE_CUDA_RUNTIME_LIBRARY=Shared` (the CMake default is the static
`cudart_static.lib`, which collides with `cudart.lib` pulled in by the shared
library's cublas/driver APIs: LNK2005/LNK1169; the shared runtime is the
`cudart64_12.dll` shipped next to the engine).
`CUDA_PATH` must point at the Toolkit root and `%CUDA_PATH%\bin` must be on
`PATH` (otherwise `nvcc`/CUDA runtime DLLs are not found). A clean CUDA build
compiles 209 `.cu` translation units and about 625 ninja targets (167 `.cu`
translation units with `WAI_CUDA_CUTLASS=0`) and takes tens of minutes; use
`-Jobs 2` when at least ~4 GB RAM is free and `-Jobs 1` on smaller machines
(parallel `nvcc`/`cl` processes are memory-hungry).

`WAI_CUDA_CUTLASS=0` adds upstream's `-DSD_CUDA_CUTLASS_PATH=` switch, which
disables the CUTLASS/CuTe kernels (`src\core\cuda\cute_attention.cu`,
`i8_*.cu`, `bf16_gemm.cu`). On the 8 GB test machine, `cute_attention.cu`
failed in `cicc` with `catastrophic error: out of memory` even when compiled
alone (the pagefile is capped at 2 GB, commit limit ~9.8 GB); with Cutlass
disabled the engine uses the ggml CUDA kernels and ggml FlashAttention
(`GGML_CUDA_FA=ON`) instead. On a machine with more RAM omit
`WAI_CUDA_CUTLASS` to build the upstream default with CuTe attention/INT8
kernels. After the link step `scripts\build_engine.ps1` copies
`cudart64_*.dll`, `cublas64_*.dll` and `cublasLt64_*.dll` from
`%CUDA_PATH%\bin` next to `stable-diffusion.dll` so the installed application
does not need the CUDA Toolkit. The worker loads the engine DLL with
`LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS`, which
makes the loader find those three DLLs in the engine directory. A relative
engine path is converted with `std::path::absolute` first, because
`LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR` rejects relative DLL paths.

The Vulkan engine is built with `-DSD_VULKAN=ON`, `-G Ninja`, Release shared
libraries and `SD_BUILD_PCH=ON`; ggml generates SPIR-V shaders with `glslc`
from the SDK (about 800 shader-generation steps and ~850 ninja targets on a
clean build, so expect a long compile). The script sets
`$ErrorActionPreference='Continue'` around the compiler invocation and decides
success by the real exit code, because Windows PowerShell 5.1 turns compiler
messages on stderr into terminating errors under `Stop`. `VULKAN_SDK` must point
at a complete SDK (headers, `Lib\vulkan-1.lib`, `Bin\glslc.exe`, SPIRV-Headers
CMake config) and its `Bin` directory must be on `PATH`.

Outputs per backend (staged into `engines\<backend>\` and left in
`inference\stable-diffusion.cpp\build\<backend>\bin\`):

- `stable-diffusion.dll` (shared library loaded by the Rust worker),
- `vocab_data\*.bin` (8 tokenizer data files, ~27.8 MB),
- `sd-cli.exe`, `sd-server.exe` (diagnostics; not required at runtime),
- for CUDA only: the three CUDA runtime DLLs copied from `%CUDA_PATH%\bin`
  next to `stable-diffusion.dll` — `cudart64_12.dll`, `cublas64_12.dll`,
  `cublasLt64_12.dll` (the ggml/ggml-cuda code is linked into
  `stable-diffusion.dll`).

`GGML_NATIVE=ON` is used for the CPU build so the engine targets the local CPU
features (AVX on the Xeon E5-2680 v2 test machine). On machines with older CPUs,
rebuild on the target machine or turn `GGML_NATIVE` off.

## Full build script

```powershell
.\scripts\build.ps1                     # detect tools/backends, stage engine, release build, tests, package, installer
.\scripts\build.ps1 -Backends cpu,cuda,vulkan -SkipEngine   # reuse staged engines\<backend>\ (all three shipped here), rebuild app, tests, installer
.\scripts\build.ps1 -Backends cpu,cuda,vulkan -SkipEngine -SkipTests -SkipSmoke   # repackage only
.\scripts\build.ps1 -SkipTests          # compile only
.\scripts\build.ps1 -SkipSmoke          # cargo test only, skip real generation smoke test
.\scripts\build.ps1 -SkipInstaller      # do not run ISCC
.\scripts\build.ps1 -Backends cpu,cuda -Jobs 1
.\scripts\build.ps1 -DebugBuild         # debug profile instead of release
```

What it does:

1. Verifies `cargo`/`rustc` (warns if older than 1.92), git,
   MSVC/CMake/Ninja, Python, `ISCC.exe`.
2. Prints detected GPU(s), CUDA toolchain and Vulkan SDK availability.
3. Calls `scripts/build_engine.ps1` for the requested backends.
4. Runs `cargo build [--release] --workspace` (this builds the Tauri 2 GUI
   with `crates\wallpaper-gui\webui` embedded via the default
   `custom-protocol` feature) and builds the `wai-cli` diagnostic example from
   `wallpaper-ipc`.
5. Runs `cargo test --workspace --lib` and (unless skipped) `tests\smoke.ps1`
   which starts the service in console mode with isolated data and performs
   real CPU generation through the worker.
6. Stages `dist\WallpaperAI\` with the four binaries, `tools\wai-cli.exe`,
   `engines\<backend>\` for the requested backends (`cpu`, `cuda`, `vulkan` in
   this delivery, including the CUDA runtime DLLs inside `engines\cuda`),
   `redist\MicrosoftEdgeWebView2Setup.exe` when present under
   `installer\redist\`, and documentation.
7. If `ISCC.exe` is present, compiles `installer\WallpaperAI.iss` into
   `dist\WallpaperAI-Setup.exe`.

On low-RAM machines set `-Jobs 1` for the C++ build and
`$env:CARGO_BUILD_JOBS = '1'` for Cargo. Parallel `rustc` invocations can abort
with `STATUS_STACK_BUFFER_OVERRUN` when RAM is exhausted. Also unset any
`http_proxy`/`https_proxy` variables that break crates.io access in restricted
environments.

## Manual Rust build

```powershell
$env:http_proxy = $null; $env:https_proxy = $null
cargo build --release --workspace
cargo build --release -p wallpaper-ipc --example wai-cli
cargo test --workspace --lib
```

Binaries in `target\release\`:

| Binary | Crate |
| --- | --- |
| `WallpaperAI.exe` | `crates/wallpaper-gui` (bin name `WallpaperAI`); Tauri 2 + WebView2 GUI with the static frontend from `crates\wallpaper-gui\webui\` embedded in the binary |
| `WallpaperAIService.exe` | `crates/wallpaper-service` |
| `WallpaperAIUserAgent.exe` | `crates/wallpaper-agent` |
| `WallpaperAIInferenceWorker.exe` | `crates/wallpaper-inference` |
| `examples\wai-cli.exe` | `crates/wallpaper-ipc` (diagnostics/tests) |

Running from `target\release` during development requires the engine and model
layout. The worker is looked up in the service's `app_home` and then next to
the service executable. Either copy `engines\` beside the binaries or set:

```powershell
$env:WALLPAPER_AI_HOME = 'D:\opencode\WallpaperAI'
$env:WALLPAPER_AI_DATA_DIR = 'D:\opencode\WallpaperAI\build\test_data'
```

`WALLPAPER_AI_DATA_DIR` overrides the per-user data directory and is intended
for isolated tests. For a realistic test, hard-link or copy the model into
`<data dir>\models\`.

The GUI is a Tauri 2 application. `crates\wallpaper-gui\build.rs` calls
`tauri_build::build()`; `tauri.conf.json` points `frontendDist` at `webui`, a
static HTML/CSS/ES-module frontend with no build step, and the default
`custom-protocol` feature (`tauri/custom-protocol` in
`crates\wallpaper-gui\Cargo.toml`) embeds those files into `WallpaperAI.exe`
at compile time. Changing files under `crates\wallpaper-gui\webui\` triggers a
rebuild of the crate. No Node.js, bundler, Tauri CLI or network connection is
required. Native dialogs, clipboard and Explorer integration come from the
small Rust bridge in `crates\wallpaper-gui\src\main.rs` (`rfd`, `arboard`,
`windows`); the GUI still receives all data from the service over IPC.

## Installer

The Inno Setup script is `installer\WallpaperAI.iss`. It:

- installs the four binaries into `{autopf}\WallpaperAI`, `tools\wai-cli.exe`
  when present in `dist\WallpaperAI`, and the engine directories
  (`engines\cpu`, and `engines\cuda` / `engines\vulkan` only when present in
  `dist\WallpaperAI`),
- creates `%ProgramData%\WallpaperAI\{models,loras,logs,tmp}` (shared data,
  settings, database, logs) and the per-user `Pictures\Wallpaper AI` folder for
  generated images,
- verifies the Microsoft Edge WebView2 Runtime (client GUID
  `{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}`) before registering the service.
  If it is missing and `redist\MicrosoftEdgeWebView2Setup.exe` was staged from
  `installer\redist\`, setup runs it silently (`/silent /install`), checks
  again, and aborts with a clear message asking to install the Evergreen
  Runtime and re-run setup if it still cannot be found. The runtime is never
  uninstalled,
- stops the service and ends any hidden `WallpaperAI.exe` /
  `WallpaperAIUserAgent.exe` tray processes before copying files (upgrades),
- registers the Windows Event Log source `WallpaperAIService` in the
  Application log (`[Registry]`; removed on uninstall),
- registers `WallpaperAIService` with `sc.exe` (display name
  "Wallpaper AI Background Service", `start= delayed-auto`, `obj= LocalSystem`)
  and configures recovery actions `restart/5000/restart/15000/restart/60000`,
  `reset= 86400`, `failureflag 1`, then starts the service,
- registers the per-user agent and hidden GUI autostart under
  `HKLM\Software\Microsoft\Windows\CurrentVersion\Run` values
  `WallpaperAIUserAgent` and `WallpaperAI` (`--autostart`),
- creates Start Menu shortcuts (and an optional desktop shortcut),
- does **not** include, download or import models (`models\*` is never in
  `[Files]`; `dist\WallpaperAI` staging contains no model files) and does
  **not** start any generation job.

Compile it manually after staging `dist\WallpaperAI`:

```powershell
& "C:\Program Files (x86)\Inno Setup 6\ISCC.exe" installer\WallpaperAI.iss
# -> dist\WallpaperAI-Setup.exe
```

Uninstall stops and deletes the service, removes the Event Log source key and
the agent/GUI Run entries, kills running agent/GUI processes, removes installed
files and shortcuts, and keeps user data (models, images, history, settings,
logs) and the data directories.

Alternative setup scripts (run elevated; they do not need Inno Setup):

```powershell
.\scripts\install-app.ps1                                  # copy dist\WallpaperAI -> %ProgramFiles%\WallpaperAI, shortcuts, service, Event Log source, HKLM Run, start; never copies models
.\scripts\install-app.ps1 -SourceDir D:\builds\WallpaperAI -InstallDir "C:\Program Files\WallpaperAI" -NoStart -NoAutostart -NoShortcuts
.\scripts\uninstall-app.ps1                                # stop/delete service, Event Log source, Run entries, processes, shortcuts and the install folder (keeps user data/logs)
.\scripts\uninstall-service.ps1                            # stop/delete service + Event Log source + Run entries only
.\scripts\install-service.ps1                              # wrapper around create-backend-service.ps1 (service registration only)
```

`install-app.ps1` checks that the four executables and
`engines\cpu\stable-diffusion.dll` exist in the source folder, verifies the
WebView2 Runtime and installs it from a staged
`redist\MicrosoftEdgeWebView2Setup.exe` if missing (throwing a clear error if
it still cannot be found), stops running clients/service before replacing
files, copies `engines\`, `tools\` and `redist\` and delegates service/Event
Log/autostart registration to `create-backend-service.ps1`. The user imports a
compatible model after first launch (`Import model...`); the setup never
includes one.

The status of CUDA/Vulkan engine builds is recorded in `docs\LIMITATIONS.md`
and `docs\TEST_RESULTS.md`.
