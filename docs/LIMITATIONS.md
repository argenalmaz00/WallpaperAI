# Known limitations

This file lists only limitations that are real in this delivery. Items marked
NOT TESTED are things that were not executed in this environment; they are not
claims of failure or success.

## Inference backends

- **CPU, Vulkan and CUDA are the staged engines; CPU and Vulkan are verified
  with real generations.** All three are built from the pinned
  `stable-diffusion.cpp` revision (`4aaf34b9…`) with MSVC and loaded through
  the FFI worker (see `docs/TEST_RESULTS.md`). The shipped engines are
  `engines\cpu`, `engines\vulkan` and `engines\cuda`; `auto` resolves to CUDA
  when `engines\cuda` is installed *and* its device probe in the active user
  session reports a CUDA device, otherwise to Vulkan (default GPU device
  `Vulkan0`, NVIDIA GeForce RTX 4060 on the test machine), then CPU.
- **The CUDA engine is built and shipped, but real CUDA kernel execution (Test
  2) is NOT TESTED on this machine.** CUDA Toolkit 12.9.1 (`nvcc` 12.9.86,
  headers, `cudart`, `cublas`, `cublasLt`, `thrust`) is installed system-wide
  and `engines\cuda` was built from the pinned revision with
  `scripts\build_engine.ps1 -Backends cuda` (`WAI_CUDA_ARCHITECTURES` default
  `89-real;89-virtual` = RTX 40xx Ada SASS + PTX for newer cards). The engine
  directory contains `stable-diffusion.dll` (with ggml/ggml-cuda linked in),
  the runtime DLLs `cudart64_12.dll`, `cublas64_12.dll`, `cublasLt64_12.dll`,
  `sd-cli.exe`, `sd-server.exe` and `vocab_data\`. The engine is built with
  upstream's `-DSD_CUDA_CUTLASS_PATH=` switch (`WAI_CUDA_CUTLASS=0`, CUTLASS/CuTe
  kernels disabled): on this 8 GB VM (2 GB pagefile) `cute_attention.cu` makes
  `cicc` abort with `catastrophic error: out of memory` even when compiled
  alone; the ggml CUDA kernels and ggml FlashAttention (`GGML_CUDA_FA=ON`)
  remain, but the CuTe attention and CUTLASS INT8/bf16 GEMM kernels are not in
  this build (rebuild without `WAI_CUDA_CUTLASS=0` on a machine with more RAM
  to include them). The machine is a Hyper-V VM with GPU
  paravirtualization (GPU-PV), where the CUDA driver (`nvcuda.dll` →
  `nvcuda64.dll` 32.0.16.2147, "CUDA UMD 13.5" per `nvidia-smi`) fails to
  initialize inside the virtual render driver: a compiled CUDA runtime probe
  returns `cuInit=2` (CUDA_ERROR_OUT_OF_MEMORY), `cudaGetDeviceCount=2` with
  count 0 and `cublasCreate=1`, both normal and elevated, even though
  `nvidia-smi` and Vulkan see the RTX 4060 (driver 621.47, 8 GiB). The probe
  of the staged engine shows the same: `sd-cli.exe --list-devices` lists no
  CUDA device. So on this machine the CUDA engine cannot execute kernels; that
  path is NOT TESTED, not claimed to work here, and no GPU-PV/display driver
  files were modified to try to force it. Because of this the service checks
  the installed CUDA engine before selecting it: in session 0 it runs a
  short-lived `--probe-devices` worker in the active user session (as for the
  Vulkan probe) and requires a device with `backend == "cuda"`; the result
  (including a negative one) is cached for 30 s. When the CUDA engine is
  installed but exposes no CUDA device, `auto` and an explicit `cuda` selection
  (GUI, schedules, `wai-cli --backend cuda`, global settings) fall back to the
  next installed engine (Vulkan, then CPU), the worker performs a real
  generation on that engine, the service log records `CUDA inference engine is
  installed but exposes no usable CUDA device in the active session; using
  the 'vulkan' engine instead (the job history records the actual backend)`,
  and job history plus the GUI completion toast report the backend that
  actually ran (`vulkan`), never `cuda`. When `engines\cuda` is absent
  entirely, the older `CUDA inference engine is not installed; using the
  'vulkan' engine instead` warning is logged instead. On a machine with a
  normal NVIDIA driver where the CUDA probe reports a `cuda` device, the same
  engine is selected and used directly; that execution path is covered by unit
  tests (`pick_backend_*`) but was not executed here. Explicitly requesting
  `vulkan` or `cpu` is strict: a missing engine or GPU device fails the job
  instead of falling back. Prebuilt upstream CUDA binaries were evaluated
  earlier and found impractically slow in this VM (~110 s per step); the
  shipped CUDA engine is our own build from the pinned source.
- **Vulkan requires a Vulkan-capable GPU driver.** The engine links the system
  Vulkan loader (`vulkan-1.dll`, part of current NVIDIA/AMD/Intel graphics
  drivers); on this machine `vulkaninfo` reports Vulkan 1.4.357 and the RTX
  4060. The engine DLL is large (about 52 MB) because it embeds the compiled
  SPIR-V compute shaders. The first inference in a fresh worker compiles
  pipelines and loads the model, which adds one-off latency (a direct `sd-cli`
  512×512/8-step run took 86.4 s cold; through the console service the same
  job took 34.0 s, and through the installed service after earlier runs 5.8 s).
  The Vulkan engine build is reproducible with Vulkan SDK 1.4.370 (see
  `docs\BUILD.md`); the SDK itself is a build-time tool and is not shipped.
- **Vulkan inside the Windows service (GPU-PV session-0 limitation and
  workaround).** On this Hyper-V GPU-PV guest the NVIDIA Vulkan driver only
  enumerates the GPU in an interactive user session, not in the LocalSystem
  service's session 0. A worker started by the service in session 0 saw only
  the CPU device and the Vulkan engine silently generated on the CPU while
  history recorded `backend = "vulkan"`. The service now enumerates WTS
  sessions (`WTSEnumerateSessionsW`/`WTSQuerySessionInformationW`), chooses a
  user session (active RDP/interactive session preferred, then a console
  session with a signed-in user, then the newest; the service's own session is
  excluded; console-mode services keep using normal child processes) and
  launches `WallpaperAIInferenceWorker.exe` (and short-lived device probes) in
  that session through `WTSQueryUserToken` + `DuplicateTokenEx` +
  `CreateProcessAsUserW` (`crates\wallpaper-core\src\sysinfo.rs`,
  `crates\wallpaper-service\src\winsession.rs`, `state.rs`, `runner.rs`). This
  matters when Windows reports the console session as
  `WTSGetActiveConsoleSessionId()` while nobody is signed in there and the real
  user is in an active RDP session (verified live: `rdp-tcp#0` session 1 for
  `user`, console session 2 Connected with no user; worker launched in session
  1 and `nvidia-smi` showed RTX 4060 load). Token acquisition retries 3×150 ms
  and re-enumerates sessions. Both the runner pre-flight and `Engine::load`
  reject a GPU backend when no device of that backend is exposed, so without a
  logged-in interactive user (or on a machine where the driver still hides the
  GPU) a GPU job fails with a clear message instead of silently running on CPU.
  The worker launched in the user session runs as that interactive user and
  therefore needs access to the model/image paths the service passes (normal
  shared `%ProgramData%\WallpaperAI` layout). A 5 s runner ticker restarts
  the worker if its session disappears or if it still runs in the service
  session while a user session is available; an unexpected worker exit
  mid-job is detected immediately, the job is marked `interrupted`, and the
  worker is respawned in the user session (~1.5–2 s; verified live). Live
  logoff, RDP disconnect/reconnect, second-user-session creation and fast user
  switching were **NOT TESTED** without losing the remote session in this VM;
  the selection and restart decisions are covered by unit tests
  (`select_user_sessions`, `worker_restart_follows_interactive_session_liveness`).

## Performance and memory

- CPU inference is slow on the test machine (Xeon E5-2680 v2, 8 GB RAM, AVX
  only): 128×128, 2 steps took about 69 s in an unoptimized debug build through
  the service (including model load) and a tiny single-step smoke image takes
  tens of seconds; 512×512 at 20 steps is not practical to test to completion
  here. The default Settings
  values (512×512, 20 steps) come from the specification, not from measured
  CPU performance on this hardware.
- **Worker lifecycle on service crash (fixed).** If the service process dies,
  the worker's stdin closes; the worker cancels any active generation and exits
  promptly (busy worker ≈11 s in the test, idle worker immediately) so it does
  not linger as an orphan holding the ≈1.6 GB model. SCM restarts the service
  using failure actions 5 s / 15 s / 60 s (reset after 86400 s without failure);
  note that a second crash within that period waits 15 s, not 5 s. The running
  job is marked `interrupted` by the restarted service. When the worker is
  killed while the service stays alive, an active job is marked `interrupted`
  and the runner restarts the worker after a 1500 ms backoff in the user
  session (new PID, `restarts` incremented; measured 1966 ms from kill to the
  respawned worker in the installed verification). Killing an **idle** worker
  is not noticed by the session ticker; it is detected on the next job/probe
  write or via `RestartWorker`.
- Peak memory for a job includes the 1.46 GiB model plus activations; on an
  8 GB RAM machine a full-size generation can still fail or thrash under memory
  pressure. Quiet mode's
  memory-budget check rejects jobs whose estimated working memory exceeds the
  configured budget instead of letting the system run out of memory. The working
  memory estimate covers activation buffers and runtime overhead; on CPU the
  1.46 GiB weights are memory-mapped by the engine and not counted, on GPU the
  weights are covered by the separate VRAM check. Measured on CPU (128×128,
  1 quiet thread): worker working set peaked at 1699 MB and private bytes at
  1901 MB (budget 2048 MB); quiet mode does not unload the ≈1.5 GiB model from
  RAM. Its CPU-side savings are one thread/core affinity (`0x1`), BelowNormal
  priority, `auto_fit` and VAE tiling (see `docs/TEST_RESULTS.md` §9.8).
- **VRAM pre-check and `Quiet GPU cap (MB)` are verified on the Vulkan engine
  only.** Before a job the service queries free VRAM through `sd_device_memory`
  (`probe_devices`) in the session where the worker runs and rejects the job
  only when the device has less than the 256 MB reserve free. The pixel-based
  estimate (weights + scaled activation buffers + 1.2 GiB runtime + 256 MB
  reserve) is logged for information but no longer rejects jobs: once the
  worker kept the model resident, an 8 GB card reported about 4072 MB free while
  the estimate asked for 9025 MB at 1920×1080, and the old gate refused jobs
  the engine completes. The engine's `auto_fit` and VAE tiling now decide
  whether the job fits; GPU outputs above 1 megapixel additionally enable VAE
  tiling up front (`should_tile_vae`). Verified live on the installed service:
  a 1920×1080 Vulkan job completed with real GPU load (see
  `docs/TEST_RESULTS.md` §12); the CUDA-labelled job ran the same Vulkan engine
  as an honest fallback. During service jobs `nvidia-smi` peaked at 3540 MiB
  (128×128), 4303 MiB (512×512/8 steps) and 3740 MiB (quiet 128×128); the
  installed service's 512×512/8-step job peaked at 4300 MiB. A quiet Vulkan job
  ran with `vram_limit=Some(3072) MB` (passed to the engine as `max_vram` with
  `auto_fit`), one quiet thread (`cores=0x1`, BelowNormal) and completed in
  7627 ms. The CPU backend is not subject to the VRAM check; real CUDA execution
  could not be exercised here (see the CUDA note above).
- **The RAM pre-check estimate remains conservative** (activation buffers +
  1.2 GiB runtime on GPU + 256 MB reserve): it is enforced before every job and
  can refuse a large-resolution job on a low-RAM host even when the GPU itself
  could hold the buffers. Lower the resolution, close memory-heavy
  applications or use a machine with more RAM.
- **CPU core selection is limited to 64 logical processors** (one Windows
  processor group). A machine with more than 64 logical CPUs would only see the
  first group; `parse_core_mask` rejects indices >= 64. Affinity is applied to
  the inference worker process (`SetProcessAffinityMask`) and restored after
  each job; the service itself is not restricted.
- **Full-power boost detection depends on the desktop agent** for exact idle
  time and lock state; if the agent is not running, lock state falls back to
  `WTSSessionInfoEx` and idle time is only available when the service itself
  runs in the interactive session (not in session 0). A locked desktop with no
  signed-in user is treated as "no user": schedules pause and background work is
  cancelled, not boosted.
- **Presence boost and user-switch cancellation are verified by logic tests and
  simulated agent polls, not by a real second Windows user account / fast user
  switching on this machine** (see `docs/TEST_RESULTS.md`). User resolution
  prefers a console session with a signed-in user, then the most recently seen
  online agent's session, then the first active user session from WTS
  enumeration (with an RDP-only logon, session 1 is the interactive owner).
  When several active user sessions exist only the selected one owns
  background work; a GUI running in a different simultaneous session is not
  the interactive owner, its background jobs are not served and its manual
  jobs do not auto-apply to the selected user's desktop.
- Building the C++ engine and the Rust workspace in parallel can exhaust RAM on
  low-memory machines. Use `-Jobs 1` and `CARGO_BUILD_JOBS=1` there; a parallel
  Cargo build on the 8 GB test machine failed once with
  `STATUS_STACK_BUFFER_OVERRUN` in `rustc` and was rerun single-threaded.

## Models

- Only `stable-diffusion-v1-5-Q4_0.gguf` was downloaded and verified. Other
  families supported by upstream (SDXL, SD3, FLUX, etc.) are untested here and
  may need extra files (VAE, text encoders) not handled by the one-file import
  flow.
- Import accepts `.gguf`, `.safetensors` and `.ckpt` by extension, then relies
  on the engine probe for real compatibility. A model can pass the extension
  check and still be reported as unsupported.
- No model download/manager is included by design; the user supplies the file.
- The 512×512 generation quality check with a full step count was not completed
  on CPU within a reasonable time; image content quality at practical step
  counts is therefore not demonstrated beyond the small, low-step test images
  (which are visibly noisy/blurry as expected for 1-2 steps).

## LoRA adapters, desktop fit and per-schedule options

- **LoRA adapters** are applied through `stable-diffusion.cpp`'s per-image
  `loras` option (`sd_opt_set_loras` with `sd_lora_t {is_high_noise,
  multiplier, path}`). One or more adapters can be attached with weights in
  Settings (default set), on the Generate page and per schedule. By default the
  service copies imported files into `%ProgramData%\WallpaperAI\loras`; with
  the Settings checkbox «Copy imported models and LoRA files into the library
  folder» unchecked (setting `copy_imports_to_library=false`), imported models
  and LoRA adapters are registered at their original path and used in place
  without copying, so files on another drive never consume space on drive C:.
  Removing an in-place entry from the list only deletes the database record and
  leaves the original file untouched; if the original file is moved or deleted,
  the model shows status `missing` and a LoRA is rejected with a clear error.
  The service resolves any
  attached adapter to an existing file before enqueueing (a missing file or a
  removed library entry fails the enqueue with a clear error instead of being
  skipped silently), and the engine validates the file when loading it. The
  format support is limited to what the pinned engine build accepts
  (`.safetensors` etc. — the extension filter is not a compatibility
  guarantee). An imported adapter's status changes from `unverified` to `ready`
  only after a generation that used it completed. Only LoRA pairs with
  standard (non high-noise) weights are exposed in the UI. Removal of an
  adapter that is referenced by a running or queued job is refused; removal
  also strips it from the default set and from every schedule.
- **Upstream LCM-LoRA (`lcm-lora-sdv1-5`) test note**: LoRA application was
  exercised with a real adapter downloaded for testing; see
  `docs/TEST_RESULTS.md` for exactly which adapter, steps and output were
  produced. No LoRA files are shipped with the installer.
- **Output dimensions are aligned by the engine to the model's 64-pixel grid**
  (`align_image_dimension` in `inference\stable-diffusion.cpp\src\core\image_geometry.cpp`,
  called from `src\api\generation_program.cpp`): the nearest multiple of 64 is
  used. Requesting 1920×1080 produces a 1920×1088 PNG and 1280×720 produces
  1280×704. `jobs.params` keeps the requested size; `Done`, job history and the
  PNG carry the aligned size (verified live in `docs/TEST_RESULTS.md` §12).
  Sizes already on the 64-pixel grid (128×128, 512×512, 1920×1920, 1280×768…)
  are unchanged.
- **Desktop fit / upscaling** is a post-process on the decoded image
  (`plan_fit` / `GeneratedImage::fit_to_desktop`): centre crop to the primary
  monitor aspect, then Lanczos3 resize to the exact monitor size when
  upscaling is allowed or when the image is larger than the desktop. Without
  `Allow Lanczos upscaling`, an image smaller than the desktop is only cropped
  to the desktop aspect at its native size; Windows then places it with the
  configured wallpaper fit mode. The target size comes from the primary
  monitor reported by the user agent, otherwise from
  `GetSystemMetrics(SM_CXSCREEN/SM_CYSCREEN)` of the service process. Fit
  runs only for the primary monitor; multi-monitor desktops with different
  sizes are NOT TESTED. Fit is applied to manual, scheduled, idle and
  lock-triggered jobs.
- **Per-schedule backend/model/LoRA/prompts/conditions** are stored in each
  `Schedule.params` with defaults for older schedules (no override → global
  settings). A schedule's prompt choice is independent of its timing mode: a
  fixed prompt / negative prompt, or a non-empty `prompt_list` of entries
  (each with a required prompt and optional negative prompt) from which one
  entry is picked uniformly per run; an empty fixed prompt is rejected for
  every mode except `seasonal`, which keeps the built-in seasonal prompt
  fallback. The separate random timing mode was removed; legacy schedules with
  `mode: "random"` are migrated to `interval` on load and before save. Old
  schedules using the removed global random categories or `custom_prompt` are
  migrated on load/save (`custom_prompt` → fixed prompt, `custom:` category
  entries → `prompt_list` entries); schedules that used only built-in category
  names lose them and require the user to enter a prompt or list before they
  can be saved again, while existing rows still load. Idle/lock triggers use
  the fixed global prompt and negative prompt.
  A per-schedule `backend` of `auto` prefers CUDA → Vulkan → CPU
  among installed engines, skipping CUDA when its device probe exposes no CUDA
  device; an explicit `cuda` falls back to installed Vulkan/CPU when no CUDA
  engine is present or when the installed CUDA engine exposes no usable CUDA
  device (history records the actual backend), while an explicitly selected
  `vulkan` or `cpu` engine that is not installed (or has no visible GPU
  device) fails the job with the existing "engine not installed" / device
  error. Pre-run
  conditions are checked by the service loop every 10 s before a due schedule
  is enqueued: CPU %, free RAM, idle minutes and lock state come from the
  service's own metrics / presence snapshot; if a condition is not met the run
  is deferred and logged, retried every 30 s, and skipped (with a warning log
  and the next occurrence computed) after 15 minutes for normal schedules;
  schedules with "Require desktop locked" wait for the lock to be reported
  while a user is signed in. Battery policy (`Pause schedules on battery`)
  still postpones schedules by 10 minutes. A condition that remains false is
  never bypassed.
- **Schedule drawer**: creating and editing a schedule happens in an in-app
  right-side drawer rendered by the GUI webview, not in a separate OS window.
  Date, time and weekday controls are HTML form inputs inside the drawer, so
  nothing depends on OS picker dialogs. Layouts were checked with automated
  mock-browser sweeps at 1280×720–3840×2160 and 100–200% scaling in RU/EN and
  both themes; the packaged Tauri build on a real DPI-scaled desktop was not
  exercised in this environment.
- **Lock-triggered background generation** (`Generate when the desktop gets
  locked`) fires from a real unlocked→locked transition reported by the
  presence snapshot, after the same pre-checks as idle generation (user signed
  in, not paused, worker idle, battery policy, CPU and free RAM thresholds)
  with a 5-minute cooldown between lock triggers; while still locked the
  checks are retried. It requires the user-agent's lock reporting (or the
  service's own WTS session state in console mode) to observe the transition;
  the physical lock/unlock transition was not exercised in this environment
  and is documented as NOT TESTED in `docs/TEST_RESULTS.md`. The condition
  evaluation used by the trigger is covered by unit tests; the live
  unlocked→locked transition itself was NOT TESTED.

## Windows startup and environment

- **Windows restart test (Test 8) was NOT TESTED.** Reboots are outside what
  can be safely performed in this session; instead the service registration,
  delayed-auto start type, recovery flags, HKLM Run entries (agent and hidden
  GUI `--autostart`) and a real installed service start were verified via SCM
  tools (`sc.exe qc/query`, registry queries, service log) after installation.
  Launching the clients at a real logon of a second/new user was simulated by
  running the Run commands directly, not by logging in. See
  `docs/TEST_RESULTS.md` for exactly what was and was not run.
- **Offline test (Test 10)** was verified by blocking outbound traffic for all
  four application executables with Windows Firewall rules during a real
  generation; the job completed and the rules were removed. A physical
  network-adapter disconnect was NOT TESTED because the remote test harness
  depends on the network. The application contains no network client code for
  generation, model loading, IPC or scheduling; all inference uses local files
  and local pipes.
- The GUI and agent were tested by launching processes and exercising controls
  with mouse clicks and window screenshots (including the tray icon bitmap,
  left-click show and the three-item context menu where the session allowed
  automation; see `docs/TEST_RESULTS.md`).
- The GUI is a Tauri 2 window hosted by the Microsoft Edge WebView2 Runtime
  with a frameless window and a custom HTML titlebar. The main window is
  resizable (initial 1440×900, minimum 560×360) and lays out its pages
  responsively. WebView2 is a hard runtime dependency: the Inno Setup installer
  checks for the Evergreen Runtime and installs it from the staged
  `redist\MicrosoftEdgeWebview2Setup.exe` when missing (otherwise it aborts
  with instructions); without WebView2 the app cannot open its window. The UI
  was exercised in a mock-browser harness (Playwright Chromium) at 1280×720,
  1366×768, 1920×1080, 2560×1440, 3840×2160 and at 150%/200% equivalent
  viewports (1092×614, 960×540) in RU/EN and light/dark: no horizontal
  overflow, clipped text or console errors were found. The packaged Tauri
  binary, real per-monitor DPI scaling, Windows Contrast Themes and
  screen-reader accessibility were not exercised here.
- All application executables (GUI, service, agent, worker, installer) embed
  the application icon as a Win32 icon resource (multi-size ICO 16–256 px);
  the Tauri window/taskbar icon uses `crates\wallpaper-gui\icons\icon.ico`.
  Windows may cache stale taskbar/Explorer icons for the same path after an
  upgrade, in which case Explorer or the icon cache needs a refresh.
- Theme support covers the in-app System / Light / Dark setting plus six
  additional palettes (light: Sepia, Rose, Slate; dark: Forest, Ocean, Aurora);
  System follows the Windows `AppsUseLightTheme` value. All themes share the
  semantic CSS token set and are checked for WCAG text contrast by
  `scripts/check-themes.mjs`. Windows Contrast Themes (high contrast) and the
  DWM accent color on title bars are not specifically handled; the custom HTML
  titlebar follows the in-app theme tokens.
- The GUI follows the Windows "app mode" (`AppsUseLightTheme`), not the
  separate "Windows mode" (`SystemUsesLightTheme`) setting.

## Logging and backend monitoring

- **Event Log source registration is required for Event Log output.** Both the
  Inno installer and `scripts\create-backend-service.ps1` create
  `HKLM\SYSTEM\CurrentControlSet\Services\EventLog\Application\WallpaperAIService`
  with `EventMessageFile` pointing at the .NET Framework 4.x
  `EventLogMessages.dll` (the generic message table that displays the inserted
  string as the message). If that framework file is missing or the key is not
  registered, the service's file and console logging keep working; the Event
  Log sink disables itself with a note in the log file. Event Viewer rendering
  relies on the .NET Framework message DLL present on the tested Windows 11
  installation. `ReportEventW` accepts one string; messages are truncated to
  30 000 characters. `DEBUG`/`TRACE` records go to the file/console only.
- The SCM service has no attached console; console output is observable with
  `WallpaperAIService.exe --console` (stdout). The GUI does not read the Event
  Log; it shows the rotating file via `GetLogs`.
- **Backend monitor metrics cover only the application's own processes and
  folders:** `WallpaperAIService.exe` and the current worker PID, plus the
  recursive size of the install folder and the per-user data folder (the
  `%ProgramData%\WallpaperAI` logs folder is not included; sizes are refreshed
  at most every 10 s). CPU % is cumulative process CPU time divided by elapsed
  wall time and the number of logical CPUs, so it is a share of the whole
  machine's capacity rather than "percent of one core"; the first sample after
  service start returns 0 for CPU and I/O rates.
- **GPU monitoring** uses the PDH counter `\GPU Engine(*)\Utilization
  Percentage`, filtered by instance names `pid_<service or worker pid>_...`
  and summed/clamped to 0–100. On this Windows 11 GPU-PV VM Windows creates GPU
  Engine instances only for D3D/DXGI processes (`pid_4`/System and DWM); the
  Vulkan worker process has no PDH GPU Engine instance, so PDH returns 0.0%
  even while the job really runs on the GPU (`nvidia-smi` showed 60–90% during
  the same jobs). Therefore, when the selected backend is a GPU backend, the
  worker is running and PDH yields 0.0% or fails, the service falls back to
  **NVML** (`nvml.dll` from the NVIDIA driver, loaded with `libloading`) and
  reports device-wide GPU utilization; `gpu_note` then reads
  `NVML device-wide GPU utilization (Windows GPU Engine counters do not track
  this process)`. This fallback was verified on Vulkan: service `gpu_percent`
  peaked at 37.0% / 90.0% / 40.0% for the three test jobs while `nvidia-smi`
  showed 37% / 90% / 38% peak. Because NVML is device-wide, GPU load from other
  concurrently running applications is included while the fallback is active;
  on a machine without `nvml.dll` the PDH result (0.0% or `n/a`) is returned.
  The CPU engine keeps reporting the PDH `0.0%` (it does no GPU work) and
  occasional PDH read failures (`0xC0000BBA`) still yield `gpu_percent = null`
  (`n/a`). Counter names are English-only by design (`PdhAddEnglishCounterW`).
- The Backend monitor is an always-visible, always-expanded panel at the bottom
  of the window (minimum height about 58 px; the metrics line wraps on narrow
  windows). It has no collapse/hide control, so it permanently occupies that
  vertical space on every page. Disk I/O rates are process transfer counters
  and include pagefile-backed/file I/O attributed to the service/worker (e.g.
  model load read spikes and log writes).

## Localization, Save image and history retention

- **GUI localization (`Settings.language`, default `auto`)** ships only
  English and Russian. `auto` resolves the Windows display language through the
  GUI bridge (`api.systemLanguage()`) when the app loads or language settings
  change, mapping Russian (`ru`) to Russian and every other language to
  English. Changing the Windows display language while the GUI is running is
  not picked up until the app restarts or settings are reloaded. Russian
  coverage comes from hand-written `en`/`ru` bundles in
  `crates\wallpaper-gui\webui\js\` (`common` plus one namespace per page, in
  `i18n.js` and `js\pages\*.js`) covering navigation, pages, dialogs, toasts,
  validation and empty states; unknown keys fall back to English, and
  placeholder substitution is simple `{name}` replacement without plural or
  grammatical rules. Switching the language re-renders the current page
  without a restart. Native Windows toasts follow the resolved notification
  language (`ru`/`en`: completion `Notify` text is localized by the service and
  the live progress toast uses `AgentActions.notification_language`), while the
  agent's tray menu, service logs and CLI output, engine errors received
  verbatim, and the Inno Setup installer remain English-only. Native Windows
  file dialogs follow the OS display language, not the in-app language
  selector. Only Russian and English were exercised; other Windows UI
  languages, mixed language packs and translated layouts were not tested.
- **Save image** calls the GUI bridge's `save_image` command, which copies the
  source PNG bytes with `std::fs::copy` to the path chosen in the native save
  dialog (`rfd`); it does not transcode. Selecting the JPEG
  filter only changes the suggested/destination extension — the resulting file
  still contains PNG bytes. If the chosen filename has no extension `.png` is
  appended; the destination folder is created if needed, and overwrite
  confirmation is left to the native dialog. Cancelling the dialog is silent;
  failures surface as localized toasts. Saving works only when the source file
  still exists and does not modify history or wallpapers. Saving to a local
  writable folder and cancelling were verified; permission-denied, disk-full,
  read-only/network paths, long paths and overwrite edge cases were not tested.
- **History retention (`Settings.history_limit`)** defaults to 100 for new and
  legacy settings (`0` = unlimited, clamped by `sanitize` to `0..=100000`).
  Setting a lower limit prunes immediately on settings update, keeping the
  newest entries by `created_at DESC, rowid DESC`; the oldest rows and files
  under `C:\Users\<user>\Pictures\Wallpaper AI` are deleted permanently (raising the
  limit later cannot restore them). Pruning also runs at service startup and
  after a job completion writes history, but not periodically and not on manual
  history deletion. Only files whose recorded path is inside the service's
  `images_dir()` are removed; rows pointing elsewhere lose their DB row while
  the external file is left untouched. Legacy `settings.json` files without the
  new fields keep working from serde defaults and are not rewritten until
  settings are saved. Live verification covered pruning on settings save and
  manual Delete in an isolated profile; pruning at service startup with
  over-limit data and the job-completion call were not separately observed in
  the automated no-generation UI run (the row-selection logic is covered by
  the `prune_history` unit test).

## Features explicitly out of scope or placeholder

- **Weather page** is a placeholder. Wallpaper AI 1.0 does not fetch or display
  weather data and does not select wallpapers by weather condition.
- Desktop notifications from the agent are **native Windows 11 system toasts**
  (`Windows.UI.Notifications`, ToastGeneric XML hosted by Windows Shell) for
  quiet and background generation (quiet flag, schedules, idle, lock and tray
  sources) when `notifications_enabled` is true. They display the application
  icon, a localized title, prompt, live stage/step/elapsed status, a native
  progress bar (determinate while sampling steps are reported, indeterminate
  for queued/loading/starting/cancelling), a bound status line and a native
  `Cancel` action; the live toast text and button labels follow
  `AgentActions.notification_language` (`ru`/`en`, resolved from the
  `language` setting or the Windows UI language for `auto`). Cancel activates
  the registered `wallpaperai:cancel/<job_id>` protocol URI, which launches
  `WallpaperAIUserAgent.exe --toast-action <uri>` to send `CancelGeneration`;
  clicking the toast body activates `wallpaperai:open` to show the GUI. Ordinary
  manual foreground generation in the open GUI window intentionally shows no
  toast. When a background/quiet job finishes, a separate completion toast
  (`wai-done`) shows localized text, the application icon, the generated image
  as a hero preview and one action button: a `wallpaperai:undo` button that
  restores the previous wallpaper when the desktop was applied, or an
  `Установить обои` / `Set wallpaper` button when the image was generated
  without being applied or only the lock screen was updated. The apply button
  sends `ApplyJobWallpaper { job_id }`; the service queues the desktop apply
  and replaces the completion toast with a localized `Wallpaper updated` /
  `Обои обновлены` toast carrying the preview and the undo button. Only a
  desktop apply can be undone from the toast; a lock-screen-only update has no
  undo action (restoring the previous lock-screen image is not supported). If
  native toasts are unavailable or disabled the agent falls back to a localized
  tray balloon without the preview/buttons. Tray `Generate` actions no longer
  show an immediate "started" balloon. Unpackaged toasts
  depend on the `WallpaperAI.Desktop` AUMID
  registration, a Start Menu shortcut carrying `System.AppUserModel.ID`, and the
  per-user `wallpaperai` protocol registration (installed by Inno Setup /
  `scripts\install-app.ps1`, written by `WallpaperAIUserAgent.exe
  --register-toast`, and self-healed by the agent at startup with a per-user
  shortcut fallback if the common shortcut lacks the AUMID). Because delivery
  goes through the Windows Shell, Do Not Disturb / notification settings apply:
  when `ToastNotifier::Setting()` is not `Enabled` the agent skips the toast,
  and a toast dismissed by the user or by an action click
  (`NotificationNotFound`) is not re-shown for the same job. If registration or
  toast creation fails, the agent logs a warning and generation continues
  (completion balloon still applies). The automated UI test suite never starts
  generation, so it did not exercise a toast automatically triggered by a real
  quiet/background service job or a real Cancel/apply-click action against an
  actual job; those end-to-end paths are **NOT TESTED** automatically and are
  covered only by unit tests (job selection, completion gating/action labels,
  status/XML/data binding, URI validation), production parse-rejection checks
  for `--toast-action`, and a synthetic-job native-toast probe
  (`build\notify_verify.py`) that verified real Windows Shell toast rendering,
  live `UpdateWithTagAndGroup` progress updates, a real `mouse_event` click on
  the native Cancel button activating the probe protocol handler, and removal.
  The production `--toast-action` cancel/apply request paths against the real
  service were deliberately not invoked in tests (they would send
  `CancelGeneration` / `ApplyJobWallpaper`). See `docs\TESTING.md` §9b for the
  manual test steps.
- The scheduler runs while the service is running; scheduled jobs missed while
  the machine was off are not back-filled. On a running machine the scheduler
  ticks every 10 s, so a due job can start up to 10 s after its scheduled time
  (4.6 s observed in the installed test). "Once" schedules run when due; if the
  machine was off at that moment, behavior depends on next-run computation
  and was not exhaustively tested across timezone/DST changes.
- Wallpaper fit/style and per-monitor application are implemented through
  `IDesktopWallpaper` with a `SystemParametersInfoW` fallback. Multi-monitor
  "span" and per-monitor previous-wallpaper restore were not verified on a
  multi-monitor setup (the test machine reports a single active display; three
  display entries appeared in enumeration, one active).
- The service resolves the interactive user's data directory from the active
  interactive user session (the same WTS session enumeration used for worker
  session selection: preferred active session, then a console session with a signed-in
  user, then the newest; in an RDP-only logon this is the active RDP user, not
  the empty console session). Fast user switching triggers background-job
  cancellation and scheduler ownership transfer (the interactive owner is
  re-evaluated from WTS and agent polls), but the database, models and settings
  directory is resolved at service start and is not switched per user; multiple
  simultaneous active interactive sessions share the selected user's data
  directory and only the selected active user receives wallpaper actions.

## Build/package

- `WallpaperAI-Setup.exe` is built with Inno Setup 6; silent installation into
  `C:\Program Files\WallpaperAI` and silent uninstallation were executed and
  verified, including service removal, HKLM Run cleanup, and preservation of
  data under `%ProgramData%\WallpaperAI` and generated images in
  `Pictures\Wallpaper AI` (see `docs/TEST_RESULTS.md`). Code signing is not configured, so
  SmartScreen may warn.
- Inno Setup emits a `UsedUserAreasWarning` at compile time because
  `PrivilegesRequired=admin` is combined with per-user `{localappdata}`
  constants in the script. The installer writes machine-wide files/service/Run
  entries; per-user directories are created by the service/agent at runtime,
  and the warning does not affect silent install/uninstall, which were tested.
- Script-based install/uninstall (`scripts\install-app.ps1`,
  `scripts\uninstall-app.ps1`) uses the same staging layout and
  `create-backend-service.ps1`; see `docs\TEST_RESULTS.md` for the lifecycle
  test executed on this machine. Neither the installer nor the scripts ever
  copy model files.
- The first-run setup wizard on a completely fresh user profile was not tested
  end-to-end in the final installed build (the test user's data directory
  already contained an imported model and `first_run_done=true`).
- The installer ships `engines\cpu`, `engines\vulkan` and `engines\cuda`
  (`stable-diffusion.dll`, CUDA runtime DLLs `cudart64_12.dll`,
  `cublas64_12.dll`, `cublasLt64_12.dll`, `sd-cli.exe`, `sd-server.exe`,
  `vocab_data\`).
  Because of the CUDA runtime DLLs the installer grows substantially compared
  with the CPU+Vulkan-only build. `engines\cuda` is still optional in
  `installer\WallpaperAI.iss` (`skipifsourcedoesntexist`), so a build without a
  staged CUDA engine installs only the engines present in `dist\WallpaperAI`.
- A `LICENSE.txt` for the application itself is not provided; third-party
  licenses (stable-diffusion.cpp, ggml, Rust crates, Tauri, Inno Setup) apply to
  their respective components. The Microsoft Edge WebView2 Runtime is a
  separate Microsoft prerequisite and is not redistributed with the app; the
  installer only runs Microsoft's Evergreen bootstrapper (staged in
  `dist\WallpaperAI\redist`) when the runtime is missing.

## UI defects found by the isolated click-through UI test (20.12.2026) — fixed and verified

A scripted UI test (`build\ui_test`, 149 checks — 139 PASS, 10 FAIL; details,
screenshots and root-cause notes in `docs\TEST_RESULTS.md` §14) exercised every
screen of the installed GUI without triggering image generation. It found six
application defects, three cosmetic/status observations and one installer
copy issue. All were fixed in source, the release build was regenerated
(`build\ui_fix_build2.log`), reinstalled elevated, and re-verified in isolation
(`docs\TEST_RESULTS.md` §15; 158 rows in `results.jsonl`: 148 PASS and the 10
historical FAIL rows kept as the pre-fix record):

- **History search with zero matches kept stale rows.** `refresh_history()` /
  `refresh_jobs()` now use a length-prefixed cache signature so an empty result
  differs from the "not yet loaded" state; a no-match search clears the list
  and clearing the query restores the rows.
- **History "Show" did not open the Generate page.** `PreviewReady.navigate`
  now switches `current_page` to Generate so the prepared preview is shown.
- **"Restore previous wallpaper" did not restore the real previous image.**
  The agent records the previous wallpaper from the registry
  `HKCU\Control Panel\Desktop\WallPaper` (ignoring `TranscodedWallpaper` and
  resolving it to the real source when needed), stores the previous fit style
  (`AgentAck.previous_fit`, persisted by the service), writes the fit style on
  apply, and restores the previous file plus style/tile globally when the
  recorded monitors share one path (falling back to the per-monitor loop for
  distinct paths). Verified: registry returns to the production path and
  `TranscodedWallpaper` matches the production baseline byte-for-byte in
  difference (mean diff 0.0).
- **"Restart worker" stopped the worker without respawning it.**
  `JobCommand::RestartWorker` now spawns a fresh worker process, tracks
  `restarts`, pid, stage and session in the status snapshot; the old worker
  exited and a new live worker was reported with `stage=idle`, `restarts=1`,
  `last_error=null` (model validation no longer needed to bring it back).
- **Removing the last completed job left a ghost row** in "Queue & recent
  jobs". Fixed by the same length-prefixed signature change; the list now
  shows "No jobs yet." right after the last removal.
- **"Close button hides to tray" was not honored.** The GUI event loop now
  runs until an explicit quit, so the title-bar X hides the window to the
  tray, the process stays alive, a second launch re-shows the same window, and
  `Quit` exits cleanly.

Additional observations fixed at the same time:

- **CUDA-fallback `WARN` spam in `service.log`:** the service now logs the
  fallback warning once per configuration (`backend_warned` set), not on every
  status poll.
- **Worker `stage: unknown` at idle:** an empty worker stage is presented as
  `idle` in the status panel.
- **LoRA size `0 MB`:** `fmt_size` now formats bytes/KB/MB/GB, so an 8 KB
  adapter shows `8 KB`.
- **Nested `engines\engines` copy in `scripts\install-app.ps1`:** the target
  directory is removed before copying; installed `C:\Program Files\WallpaperAI\engines`
  contains only `cpu`, `cuda`, `vulkan` and hashes match `dist`.

Still out of scope / NOT TESTED in the isolated UI run: any
generation-dependent path (`Generate`, `Regenerate`, schedule `Run`, job
`Retry`, `Cancel` active, idle/lock auto-generation, CLI `generate`), real
Windows tray notifications/menu, multi-monitor/DPI/RDP layouts, Windows display
languages other than Russian, saving to unwritable/full/network destinations,
and real CUDA kernel execution (the CUDA engine is built, staged and installed,
but this Hyper-V GPU-PV guest still cannot initialize CUDA - `cuInit=2`, 0
devices - so the service honestly falls back to Vulkan; see
`docs\TEST_RESULTS.md` §13, §15 and §18).
