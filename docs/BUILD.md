# Build and packaging

All commands are PowerShell 5.1+ from the repository root (`D:\opencode\WallpaperAI`).
No Python runtime is needed to run the product; Python is only used by
`scripts/gen_vocab_data.py` when the C++ engine is rebuilt from source.

## Prerequisites

Common:

- Windows 10/11 x64.
- Rust stable with the MSVC toolchain (`cargo`, `rustc`), e.g. via rustup.
- Visual Studio 2022 Build Tools with "Desktop development with C++"
  (`cl.exe`, bundled CMake and Ninja). `scripts/msvc_env.bat` loads this
  environment; adjust the paths in that file if Visual Studio is installed
  elsewhere.
- Python 3 (build-time only; regenerating `build/vocab_data`).
- Inno Setup 6 (`ISCC.exe`) — only to produce `dist/WallpaperAI-Setup.exe`
  (for example `choco install innosetup -y`). Without it the build and tests
  still run; installer compilation is skipped with a warning.

Backend-specific:

- CPU: nothing beyond the C++ Build Tools.
- CUDA: NVIDIA CUDA Toolkit (`nvcc`, `CUDA_PATH` set) for a local engine build.
  On the test machine CUDA 12.9.1 was assembled locally but CUDA does not
  initialize in the Hyper-V GPU-PV guest (`cuInit=2`, 0 devices), so the CUDA
  engine was not built or shipped; real CUDA kernel execution is NOT TESTED (see
  `docs\LIMITATIONS.md`). Without `engines\cuda`, selecting CUDA falls back to
  the installed Vulkan engine (then CPU) and history records the actual backend.
- Vulkan: Vulkan SDK (`VULKAN_SDK`, `glslc`, headers, `vulkan-1.lib`). The
  Vulkan engine **was** built with Vulkan SDK 1.4.370, MSVC, CMake/Ninja from
  the pinned revision and verified with real RTX 4060 GPU generation
  (`engines\vulkan`, see `docs\TEST_RESULTS.md` §9).

CUDA and Vulkan are optional; a CPU-only build never requires either toolkit.
The shipped installer contains `engines\cpu` and `engines\vulkan`; it includes
`engines\cuda` only if that engine has been built and staged. When it is
present, an explicit `cuda` selection uses it directly; when it is absent, the
service falls back to `vulkan` (then `cpu`) and reports the backend that
actually ran.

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
# CPU + Vulkan GPU engine (what this delivery ships; Vulkan needs VULKAN_SDK)
.\scripts\build_engine.ps1 -Backends cpu,vulkan -Jobs 2

# CPU only
.\scripts\build_engine.ps1 -Backends cpu -Jobs 2

# other backends, if the toolchains are installed
.\scripts\build_engine.ps1 -Backends cuda -Jobs 1
.\scripts\build_engine.ps1 -Backends vulkan -Jobs 2

# force a rebuild
.\scripts\build_engine.ps1 -Backends cpu -Jobs 2 -Force
```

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
- `sd-cli.exe`, `sd-server.exe` (diagnostics; not required at runtime).

`GGML_NATIVE=ON` is used for the CPU build so the engine targets the local CPU
features (AVX on the Xeon E5-2680 v2 test machine). On machines with older CPUs,
rebuild on the target machine or turn `GGML_NATIVE` off.

## Full build script

```powershell
.\scripts\build.ps1                     # detect tools/backends, stage engine, release build, tests, package, installer
.\scripts\build.ps1 -Backends cpu,vulkan -SkipEngine   # stage CPU + Vulkan engines, rebuild app, tests, installer
.\scripts\build.ps1 -Backends cpu,vulkan -SkipEngine -SkipTests -SkipSmoke   # repackage only
.\scripts\build.ps1 -SkipEngine         # reuse engines\<backend>\ already staged
.\scripts\build.ps1 -SkipTests          # compile only
.\scripts\build.ps1 -SkipSmoke          # cargo test only, skip real generation smoke test
.\scripts\build.ps1 -SkipInstaller      # do not run ISCC
.\scripts\build.ps1 -Backends cpu,cuda -Jobs 1
.\scripts\build.ps1 -DebugBuild         # debug profile instead of release
```

What it does:

1. Verifies `cargo`/`rustc`, git, MSVC/CMake/Ninja, Python, `ISCC.exe`.
2. Prints detected GPU(s), CUDA toolchain and Vulkan SDK availability.
3. Calls `scripts/build_engine.ps1` for the requested backends.
4. Runs `cargo build [--release] --workspace` and builds the `wai-cli`
   diagnostic example from `wallpaper-ipc`.
5. Runs `cargo test --workspace --lib` and (unless skipped) `tests\smoke.ps1`
   which starts the service in console mode with isolated data and performs
   real CPU generation through the worker.
6. Stages `dist\WallpaperAI\` with the four binaries, `tools\wai-cli.exe`,
   `engines\<backend>\` for the requested backends and documentation.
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
| `WallpaperAI.exe` | `crates/wallpaper-gui` (bin name `WallpaperAI`) |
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

## Installer

The Inno Setup script is `installer\WallpaperAI.iss`. It:

- installs the four binaries into `{autopf}\WallpaperAI` and the engine
  directories (`engines\cpu`, and `engines\cuda` / `engines\vulkan` only when
  present in `dist\WallpaperAI`),
- creates `%ProgramData%\WallpaperAI\logs` and per-user
  `%LocalAppData%\WallpaperAI\{models,images,logs,tmp}`,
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
`engines\cpu\stable-diffusion.dll` exist in the source folder, stops running
clients/service before replacing files, copies `engines\` and `tools\` and
delegates service/Event Log/autostart registration to
`create-backend-service.ps1`. The user imports a compatible model after first
launch (`Import model...`); the setup never includes one.

The status of CUDA/Vulkan engine builds is recorded in `docs\LIMITATIONS.md`
and `docs\TEST_RESULTS.md`.
