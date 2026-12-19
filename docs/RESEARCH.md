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
| CUDA | `-DSD_CUDA=ON` (+ `GGML_CUDA_FA=ON`, arch `89-real;89-virtual`, `CMAKE_CUDA_RUNTIME_LIBRARY=Shared`; `SD_CUDA_CUTLASS_PATH=` empty with `WAI_CUDA_CUTLASS=0`) | CUDA Toolkit 12.9.1 (`nvcc` 12.9.86, `cudart`/`cublas`/`cublasLt`), NVIDIA driver | Built with the installed Toolkit 12.9.1, staged and shipped as `engines\cuda` (with `cudart64_12.dll`, `cublas64_12.dll`, `cublasLt64_12.dll`); CUTLASS/CuTe kernels are disabled because `cute_attention.cu` ran `cicc` out of memory on this 8 GB VM; the staged engine reports no CUDA device in this Hyper-V GPU-PV VM (`cuInit=2`), so real CUDA kernel execution is NOT TESTED and runtime falls back to Vulkan (§13 of `TEST_RESULTS.md`) |
| Vulkan | `-DSD_VULKAN=ON` | Vulkan SDK (`glslc`, headers, `vulkan-1.lib`), NVIDIA driver | Built (SDK 1.4.370), staged, real GPU generation verified on RTX 4060 (`Vulkan0`) |

CMake options are declared in the upstream `CMakeLists.txt` (`option(SD_CUDA ...)`,
`option(SD_VULKAN ...)`, `option(SD_BUILD_SHARED_LIBS ...)`).

Hardware in the test machine:

- CPU: Intel Xeon E5-2680 v2, 10 cores / 20 threads, AVX (no AVX2/FMA).
- RAM: Hyper-V dynamic memory (16 GB / 15.6 GiB usable during the Vulkan
  tests; 7.8 GiB visible to the OS during the CUDA engine build, pagefile capped
  at 2 GB).
- GPU: NVIDIA GeForce RTX 4060 8 GB (driver 621.47, `vulkan-1.dll` in System32)
  exposed to this Hyper-V VM through GPU paravirtualization (GPU-PV).
- CUDA Toolkit: CUDA 12.9.1 was first assembled locally; later the official
  components (`nvcc_12.9`, `cudart_12.9`, `cublas_12.9`, `cublas_dev_12.9`,
  `thrust_12.9`) were installed system-wide at
  `C:\Program Files\NVIDIA GPU Computing Toolkit\CUDA\v12.9` (`nvcc` 12.9.86),
  with `CUDA_PATH`/`CUDA_PATH_V12_9` and `%CUDA_PATH%\bin` added to the machine
  `PATH`. A CUDA runtime probe (`build\cuda_probe.cu`; also direct
  `LoadLibraryA("nvcuda.dll")` + `cuInit(0)`) in this GPU-PV guest still returns
  `cuInit=2` (CUDA_ERROR_OUT_OF_MEMORY), `cudaGetDeviceCount=2` with count 0 and
  `cublasCreate=1`, both normal and elevated, although `nvidia-smi` sees the GPU
  (driver 621.47, "CUDA UMD 13.5"; the loaded `nvcuda64.dll` is 32.0.16.2147
  from the HostDriverStore NVIDIA repository, running inside the Hyper-V
  virtual render driver `vrd.inf`). CUDA compute therefore does not initialize
  in this VM; the driver/GPU-PV stack is the blocker, not the Toolkit. The CUDA
  engine was nevertheless built from the pinned source with the installed
  Toolkit (`scripts\build_engine.ps1 -Backends cuda`, shared CUDA runtime, and
  `WAI_CUDA_CUTLASS=0` because `cute_attention.cu` exhausted `cicc` on this
  8 GB VM) and is shipped as `engines\cuda`; real CUDA kernel execution is NOT
  TESTED here. On a bare-metal
  NVIDIA machine with a working CUDA driver the service probes the installed
  CUDA engine and uses it when it reports a `cuda` device; otherwise it falls
  back to Vulkan (see `docs\LIMITATIONS.md`).
- Vulkan SDK: 1.4.370 installed locally at `D:\opencode\vulkan\sdk_final`
  (`glslc` 2026.5, headers, `vulkan-1.lib`, SPIRV-Headers); `vulkaninfo` reports
  `GPU0: NVIDIA GeForce RTX 4060`, discrete GPU, Vulkan 1.4.357.

CUDA note: prebuilt upstream CUDA binaries were evaluated but were far slower
than expected on this VM/GPU configuration (~110 s per step), making them
unusable as a substitute for a locally built engine. They are not shipped.
Vulkan note: a Vulkan runtime DLL is not the same as the Vulkan SDK; the SDK
(built with the MSVC toolchain from the pinned revision) is needed to compile
the engine and its SPIR-V shaders. The built Vulkan engine was verified with
real generations at 128×128 and 512×512 (8 steps: sampling 55.9 s, VAE decode
17.9 s, PNG 337,848 bytes) and by `nvidia-smi` showing up to 83% GPU utilization
and ~3.4 GiB VRAM during a job.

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
current staging (`engines\cpu` + `engines\cuda` + `engines\vulkan`) the service
reports `CPU` (once; CPU devices are not listed per engine) and `Vulkan0`
(NVIDIA GeForce RTX 4060, VRAM queried through `sd_device_memory`). On this
GPU-PV VM the staged CUDA engine (`engines\cuda`) exposes no CUDA device
(`cuInit=2`), so the service does not list a fake `CUDA0`/`cuda0` device and
skips the CUDA engine when choosing the backend for a job (`pick_backend` with
`cuda_usable=false`). On a machine where the CUDA probe returns a `cuda`
device, `CUDA0` is listed and chosen by `auto`/`cuda`.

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

- CUDA and Vulkan speed/stability on this machine: at the time of the initial
  research the toolchains were absent. Later both engines were built with the
  installed Vulkan SDK 1.4.370 and CUDA Toolkit 12.9.1. Vulkan was verified with
  real RTX 4060 GPU generations and installed-service runs; the CUDA engine is
  built and shipped, but the GPU-PV guest still fails `cuInit` (`cuInit=2`), so
  CUDA speed/stability on real hardware was NOT TESTED (see
  `docs\TEST_RESULTS.md` §9, §12, §13).
- Behavior on other models (SDXL, FLUX, SD3, etc.): only the SD 1.5 Q4_0 GGUF
  was downloaded and tested. The UI/engine layers are model-agnostic, but
  compatibility must be validated per file with "Validate"/`ProbeModel`.
- Long-duration memory behavior at high resolutions on low-RAM machines.
