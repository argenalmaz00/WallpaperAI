# Research — stable-diffusion.cpp and the Wallpaper AI stack

This document records what was inspected before and during implementation, and
which findings shaped the architecture.

## 1. Upstream inference project

- Repository: `stable-diffusion.cpp` (https://github.com/leejet/stable-diffusion.cpp),
  checked out under `inference/stable-diffusion.cpp`.
- Pinned revision: `4aaf34b9868d73d60405e241e1f448428e38f941`
  (tag `master-1260-4aaf34b`). The pin is recorded here so builds are
  reproducible; upstream moves quickly and adds new model families frequently.
- Language/library: C/C++ on top of ggml. No Python is used at runtime; Python
  is only used as a build-time helper (`scripts/gen_vocab_data.py`).
- Build system: CMake (3.15+) with Ninja or Visual Studio generators.
- License: see `inference/stable-diffusion.cpp/LICENSE`.

### Supported models (upstream)

The upstream README lists SD 1.x/2.x, SD-Turbo, SDXL/SDXL-Turbo, SD3/3.5,
FLUX.1/2/3 variants, Chroma, Qwen-Image, Z-Image, PixArt, and many more, plus
video and edit models. The relevant subset for this application is single-image
text-to-image models in GGUF / safetensors / ckpt form.

Only one model was downloaded and verified in this environment:

| File | Size | Family |
| --- | --- | --- |
| `models/stable-diffusion-v1-5-Q4_0.gguf` | 1,566,768,416 bytes | SD 1.5, Q4_0 GGUF |

Compatibility of arbitrary files is **not** assumed. The service validates a
model by asking the inference worker to load it with the selected engine.

### Backends (upstream)

The README lists CPU (AVX/AVX2/AVX-512), CUDA, Vulkan, Metal, OpenCL and SYCL.
This application targets the three requested by the specification:

| Backend | CMake switch | Toolchain required | Status in this delivery |
| --- | --- | --- | --- |
| CPU | `-DSD_CUDA=OFF -DSD_VULKAN=OFF` | MSVC x64 (CMake/Ninja via VS Build Tools) | Built, staged, real generation verified |
| CUDA | `-DSD_CUDA=ON` | CUDA Toolkit (`nvcc`, CUDA runtime libs) | Not built (toolkit absent); see Limitations |
| Vulkan | `-DSD_VULKAN=ON` | Vulkan SDK (`glslc`, headers, `vulkan-1.lib`) | Not built (SDK absent); see Limitations |

CMake options are declared in the upstream `CMakeLists.txt` (`option(SD_CUDA ...)`,
`option(SD_VULKAN ...)`, `option(SD_BUILD_SHARED_LIBS ...)`).

Hardware in the test machine:

- CPU: Intel Xeon E5-2680 v2, 10 cores / 20 threads, AVX (no AVX2/FMA).
- RAM: 8 GB (7.8 GB usable).
- GPU: NVIDIA RTX 4060 8 GB (driver 621.47); `vulkan-1.dll` present in System32.
- CUDA Toolkit: not installed (`nvcc` missing, no `CUDA_PATH`).
- Vulkan SDK: not installed (`glslc` missing, `VULKAN_SDK` unset).

CUDA note: prebuilt upstream CUDA binaries were evaluated but were far slower
than expected on this VM/GPU configuration (~110 s per step), making them
unusable as a substitute for a locally built engine. They are not shipped.
Vulkan note: a Vulkan runtime DLL is not the same as the Vulkan SDK; compiling
shaders/engine requires the SDK, which is absent.

## 2. Public C API

Upstream exposes `include/stable-diffusion.h`. The application binds a subset
of it dynamically with `libloading` in `crates/wallpaper-inference/src/ffi.rs`:

- `free_sd_ctx`, `new_sd_ctx` (legacy ABI) and the current option API
  (`sd_ctx_opt_create`, `sd_ctx_create`, `free_sd_ctx_opt`),
- `sd_get_default_params` / `sd_ctx_get_default_params` style defaults,
- `txt2img` / `generate_image`,
- `sd_set_progress_callback`, `sd_set_cancel_callback` / cancel flag,
- `sd_get_last_error` (or equivalent error retrieval),
- `sd_ctx_opt_*` setters: `model_path`, `n_threads`, `backend`, `vae_path`,
  `vae_tiling.enabled`.

The exact symbol names used by the build are in `ffi.rs`. Because the FFI is
loaded dynamically from `stable-diffusion.dll`, missing symbols produce a clear
"engine not installed/incompatible" error instead of a crash.

### Device selection

Devices are discovered by asking each staged engine for its devices
(`WallpaperAIInferenceWorker.exe --probe-devices --engine-dir <dir>`), not by
hardcoding GPU names. The raw ggml device names are exposed (for example
`CPU`, `CUDA0`, `Vulkan0`) and passed to the engine's `backend` option. In the
CPU-only staging of this delivery, only `CPU` is reported.

### API key findings that shaped the design

1. **Everything runs in-process through the DLL.** To keep the service stable,
   inference runs in a separate `WallpaperAIInferenceWorker.exe` process. The
   service talks to it over stdin/stdout JSON lines. A crashing or cancelled
   inference cannot take the service down.
2. **Model load is the expensive first step.** Reloading a 1.5 GB model for
   every job wastes time; the worker keeps the previously loaded model and its
   engine context between jobs while the model path, device and VAE path are
   unchanged.
3. **Cancel needs a flag.** The engine exposes a cancel callback; the worker
   also handles `Cancel` messages while generation runs on its own thread.
4. **No built-in GPU memory budgeting.** The application implements resource
   checks itself (see Architecture).

## 3. Windows build requirements and findings

- Visual Studio 2022 Build Tools with MSVC x64 (`cl.exe` 14.44) and the bundled
  CMake/Ninja were used. `scripts/msvc_env.bat` loads that environment.
- **MSVC fatal error C1060 (compiler out of heap space)** occurred when
  compiling the upstream tokenizer translation unit with the bundled vocabulary
  compiled in. Workaround: `patches/vocab.cpp` loads tokenizer data at runtime
  from `<engine dir>/vocab_data/*.bin`, generated at build time by
  `scripts/gen_vocab_data.py` (8 files, ~27.8 MB). `vocab_data` must sit next to
  `stable-diffusion.dll` for every backend.
- Limited RAM (8 GB) makes parallel C++/Rust builds fragile; `build_engine.ps1`
  defaults to `-Jobs 2` and `build.ps1` accepts `-Jobs 1`.
- Rust builds must also be memory-limited on this machine
  (`CARGO_BUILD_JOBS=1`), otherwise `rustc` can abort with
  `STATUS_STACK_BUFFER_OVERRUN` under memory pressure.
- Upstream shared library build: `-DSD_BUILD_SHARED_LIBS=ON` produces
  `stable-diffusion.dll`; helper executables `sd-cli.exe` and `sd-server.exe`
  are built for independent inference tests and diagnostics.

## 4. Independent engine verification

Before any Rust code generated an image, the CPU engine was tested directly
with `engines/cpu/sd-cli.exe` against `models/stable-diffusion-v1-5-Q4_0.gguf`.
A real PNG was produced (`build/test_cpu.png`); the run took about 150 s for a
small image on this CPU. This confirmed that the DLL, vocab data and model are
functional independent of the Rust application.

## 5. What was not established

- CUDA and Vulkan speed/stability on this machine: toolchains are absent, so
  neither build was compiled and no GPU inference was executed here.
- Behavior on other models (SDXL, FLUX, SD3, etc.): only the SD 1.5 Q4_0 GGUF
  was downloaded and tested. The UI/engine layers are model-agnostic, but
  compatibility must be validated per file with "Validate"/`ProbeModel`.
- Long-duration memory behavior at high resolutions on low-RAM machines.
