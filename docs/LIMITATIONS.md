# Known limitations

This file lists only limitations that are real in this delivery. Items marked
NOT TESTED are things that were not executed in this environment; they are not
claims of failure or success.

## Inference backends

- **CPU is the only staged and verified engine.** It was built from the pinned
  `stable-diffusion.cpp` revision with MSVC, loaded through the FFI worker and
  used for real generations (see `docs/TEST_RESULTS.md`).
- **CUDA was not built or tested.** The CUDA Toolkit (`nvcc`, `CUDA_PATH`) is
  not installed in the build environment. `scripts/build_engine.ps1 -Backends cuda`
  and the Rust service/worker code paths exist (backend selection, device
  probing, `engines\cuda` staging), but the CUDA engine build and GPU generation
  were not executed. Prebuilt upstream CUDA binaries were evaluated and found
  impractically slow in this VM/GPU setup (~110 s per step); they are not
  shipped. The UI shows CUDA as a selectable backend; with no CUDA engine
  installed, requests for it fail with a clear "engine not installed" error
  instead of faking results.
- **Vulkan was not built or tested.** The Vulkan SDK (`glslc`, headers) is not
  installed; `vulkan-1.dll` existing in System32 is only a runtime. The same
  caveat as CUDA applies.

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
  job is marked `interrupted` by the restarted service. After an external kill
  of the worker (service still alive), `status.worker` may report the previous
  state until `RestartWorker` or the next job.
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
- **VRAM pre-check and `Quiet GPU cap (MB)` are NOT TESTED on a real GPU.**
  The code queries free VRAM via `sd_device_memory` (`probe_devices`) before a
  GPU job and passes `max_vram` to the engine for quiet GPU jobs, but only the
  CPU engine is built here; the CUDA/Vulkan paths could only be compile-checked.
  The CPU backend is not subject to the VRAM check.
- **GPU working-memory need is a conservative estimate** (weights + scaled
  activation buffers + 1.2 GiB runtime + 256 MiB reserve) and may reject a
  tiny-resolution job that the engine could still fit by offloading; the error
  message suggests lowering resolution, closing GPU-heavy apps or using CPU.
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
  switching on this machine** (see `docs/TEST_RESULTS.md`). The service prefers
  the active console session; a GUI running in a different simultaneous session
  (RDP) is not the interactive owner, its background jobs are not served and
  its manual jobs do not auto-apply to the console desktop.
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
- The GUI is a Slint desktop window; it relies on the OS for window chrome and
  DPI scaling. Accessibility (screen readers) and keyboard navigation were not
  tested.
- Theme support covers standard light/dark Windows modes and the DWM accent
  color. Windows Contrast Themes (high contrast) and "Show accent color on
  title bars" are not specifically handled; the window title bar stays on the
  renderer/OS default while the client area follows the theme.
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
  and summed/clamped to 0–100. On the CPU-only test machine it returned 0.0%
  (CPU engine does no GPU work) and occasionally failed to read an instance
  (`0xC0000BBA`, counter instance disappeared between collection and read),
  in which case `gpu_percent` is `null` (`n/a` in the strip). GPU utilization
  during a real CUDA/Vulkan inference job was NOT TESTED because those engines
  are not built; the Windows counter names are English-only by design
  (`PdhAddEnglishCounterW`).
- The strip is a 30 px bar above the toast line; long values are elided on
  narrow windows. Disk I/O rates are process transfer counters and include
  pagefile-backed/file I/O attributed to the service/worker (e.g. model load
  read spikes and log writes).

## Features explicitly out of scope or placeholder

- **Weather page** is a placeholder. Wallpaper AI 1.0 does not fetch or display
  weather data and does not select wallpapers by weather condition.
- Notifications from the agent use the Windows notification area/balloon path
  available via the tray; they were not exhaustively tested across Windows
  focus-assist settings.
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
  console session. Fast user switching triggers background-job cancellation and
  scheduler ownership transfer (the interactive owner is re-evaluated from WTS
  and agent polls), but the database, models and settings directory is resolved
  at service start and is not switched per user; multiple simultaneous
  interactive sessions share the active console user's data directory and only
  the console user receives wallpaper actions.

## Build/package

- `WallpaperAI-Setup.exe` is built with Inno Setup 6; silent installation into
  `C:\Program Files\WallpaperAI` and silent uninstallation were executed and
  verified, including service removal, HKLM Run cleanup, and preservation of
  user data under `%LocalAppData%\WallpaperAI` and `%ProgramData%\WallpaperAI`
  logs (see `docs/TEST_RESULTS.md`). Code signing is not configured, so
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
- The installer does not install CUDA/Vulkan engines because they are not built
  here; `engines\cuda` / `engines\vulkan` are included automatically only if
  staged in `dist\WallpaperAI` before compiling the installer.
- A `LICENSE.txt` for the application itself is not provided; third-party
  licenses (stable-diffusion.cpp, ggml, Rust crates, Slint, Inno Setup) apply to
  their respective components.
