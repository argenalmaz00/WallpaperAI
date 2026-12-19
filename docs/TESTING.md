# Testing

Actual results for this delivery are recorded in `docs/TEST_RESULTS.md`. This
file explains how to run the tests yourself.

## 1. Rust unit tests

```powershell
cargo test --workspace --lib
cargo test -p wallpaper-service --bin WallpaperAIService
cargo test -p wallpaper-gui --bin WallpaperAI
```

`wallpaper-core` covers settings/defaults and the resource fields, CPU core
mask parsing/formatting, quiet core selection, loading old settings files,
`default_loras` sanitisation, LoRA CRUD in SQLite and old schedule params;
`wallpaper-inference` covers `plan_fit` (downscale, native crop without
upscaling, no upscale for larger sources) and the Lanczos3 desktop fit;
`wallpaper-scheduler` covers next-run computation, seasonal/random prompt
selection and `evaluate_conditions` (14 tests); the service binary tests cover
backend-monitor helpers (2 tests) and `schedule_params` per-schedule
backend/model/LoRA/condition overrides + schedule validation (3 tests); the GUI
binary tests cover LoRA selection/weight helpers, desktop-matched generation
defaults and generate-form parameter building (5 tests).

On this machine `cargo test --workspace --lib` first failed with
`LNK1181: cannot open input file "wtsapi32.lib"` because the selected Windows
SDK `10.0.28000.0` lacked `um\x64\WtsApi32.Lib`; prepending the installed
`10.0.26100.0` SDK `ucrt\x64` and `um\x64` LIB paths made the suite link and
pass (see `docs/TEST_RESULTS.md` §8).

## 1b. Resource/presence policy checks

- `Settings → CPU cores` accepts `0,2-5` (or empty for all cores); quiet jobs
  are restricted to the lowest `quiet_threads` selected cores.
- The service log records a `Job <id> policy: ...` line for every job with the
  effective mode (`quiet` or `full`, `boosted:` when the user is away/locked),
  thread count, affinity mask, VRAM cap, RAM check and priority.
- While the user is active, a quiet/tray job uses `quiet_threads`, below-normal
  priority and the quiet core mask. While the desktop is locked or idle for
  `away_minutes`, the same job runs with full threads, all selected cores and
  normal priority — still subject to RAM/VRAM/battery checks.
- Simulated `AGENT_POLL` requests (`wai-cli raw`) with a different
  `session_id`/`user` cancel queued and active background jobs and clear
  pending wallpaper actions; manual jobs stay queued and are not applied to the
  other user's desktop. The Status page shows the interactive user, lock state
  and current policy.
- Tray: own icon; left click shows the GUI; right-click menu contains exactly
  `Generate`, `Generate quiet`, `Exit`; `Exit` closes the GUI and the agent.
- Client auto-start: HKLM Run values `WallpaperAIUserAgent` and `WallpaperAI`
  (with `--autostart`), written by `scripts\create-backend-service.ps1`, the
  installer, `scripts\install-app.ps1` and `scripts\install-service.ps1`; the
  GUI starts hidden with `--autostart` and can be shown by the tray/GuiShow
  event.
- Logging: `WallpaperAIService.exe --console` prints the same formatted lines
  to stdout, its log file and the Application Event Log (source
  `WallpaperAIService`; INFO=1001, WARN=1002, ERROR=1003). Check with
  `Get-WinEvent -FilterHashtable @{LogName='Application'; ProviderName='WallpaperAIService'}`.
- Offline GUI: stop `WallpaperAIService`, launch `WallpaperAI.exe` — the window
  opens with the red-X "Service unavailable" card and the bottom strip shows
  "backend offline — CPU/RAM/disk/GPU metrics unavailable"; start the service
  and the same window reconnects, removes the card and fills the strip.
- Backend monitor: bottom "Backend monitor" strip driven by
  `GET_APP_METRICS` (`wai-cli raw build\req_app_metrics.json` with
  `{"cmd":"GET_APP_METRICS"}`) shows the service/worker PIDs, CPU %, RAM
  (working set/private), disk usage and read/write KB/s, and GPU %. With a GPU
  engine (`engines\vulkan`, backend resolves to `vulkan`) the service first uses
  the PDH GPU Engine counter and, if Windows does not track the worker process
  there (it returns 0.0%), falls back to NVML device-wide utilization
  (`gpu_note = "NVML device-wide GPU utilization ..."`). See
  `docs\TEST_RESULTS.md` §9.
- Setup scripts: `scripts\install-app.ps1` (copies `dist\WallpaperAI` without
  model files, shortcuts, service, Event Log source, HKLM Run) and
  `scripts\uninstall-app.ps1`.

## 2. End-to-end smoke test (real CPU generation)

```powershell
# after building release binaries and staging engines\cpu + models\*.gguf
.\tests\smoke.ps1 -Profile release
```

What it does:

1. Creates an isolated data directory `build\smoke_data` and hard-links/copies
   the first `models\*.gguf` into it.
2. Starts `WallpaperAIService.exe --console` with `WALLPAPER_AI_HOME` and
   `WALLPAPER_AI_DATA_DIR` pointing at the repo/test data.
3. Checks `wai-cli ping` and `wai-cli status`.
4. Submits a tiny real generation (64×64, 1 step) and waits for completion;
   verifies the output PNG exists, starts with the PNG signature, is
   non-trivial, and that history contains the job with elapsed time > 0.
5. Kills the inference worker process, verifies the service still answers
   `ping`, calls `RestartWorker`, then submits a second real generation and
   verifies it also completes.
6. Always stops the console service/worker on exit.

It uses `target\<profile>\examples\wai-cli.exe`; build it with
`cargo build [--release] -p wallpaper-ipc --example wai-cli`.

## 3. Diagnostic CLI

`wai-cli.exe` talks to the running service over `\\.\pipe\WallpaperAI`:

```powershell
$env:WALLPAPER_AI_HOME = 'D:\opencode\WallpaperAI'
$cli = '.\target\release\examples\wai-cli.exe'
& $cli status
& $cli models
& $cli devices
& $cli generate "a red apple on a wooden table" --width 128 --height 128 --steps 2 --seed 7
& $cli jobs
& $cli history
& $cli logs --lines 100
& $cli restart-worker
```

`raw '<json>'` sends an arbitrary protocol request (for example
`pause`, `run-schedule`, `delete-schedule`, `delete-history`, etc. have
dedicated commands).

For manual tests with the service started separately:

```powershell
$env:WALLPAPER_AI_HOME = 'D:\opencode\WallpaperAI'
$env:WALLPAPER_AI_DATA_DIR = 'D:\opencode\WallpaperAI\build\test_data'
$env:RUST_LOG = 'info'
.\target\release\WallpaperAIService.exe --console
```

The test data directory expects `models\<model>.gguf` (hard-link the model from
`models\`). The worker is located in `WALLPAPER_AI_HOME` (or next to the
service executable), and engines under `<home>\engines\<backend>\`.

## 4. GUI

```powershell
$env:WALLPAPER_AI_HOME = 'D:\opencode\WallpaperAI'
$env:WALLPAPER_AI_DATA_DIR = 'D:\opencode\WallpaperAI\build\test_data'
.\target\release\WallpaperAI.exe
```

Requires the service (installed or `--console`) to be running. The GUI is a
pure client; if the service is stopped it still opens normally, shows the red-X
"Service unavailable" banner and "backend offline" in the bottom monitor strip,
and reconnects automatically when the service returns (no GUI restart needed).

## 5. Test matrix (INSTRUCTION §20)

| # | Scenario | How to run | Where recorded |
| --- | --- | --- | --- |
| 1 | CPU generation | `tests\smoke.ps1`, `wai-cli generate`, GUI Generate | `docs\TEST_RESULTS.md` §1 |
| 2 | CUDA generation | Needs a working CUDA driver/toolkit (`scripts\build_engine.ps1 -Backends cuda`); on this Hyper-V GPU-PV VM `cuInit=2` (0 devices), so NOT TESTED here | `docs\TEST_RESULTS.md` §3 Тест 2 / §9.1 |
| 3 | Vulkan generation | Build/stage `engines\vulkan` with `VULKAN_SDK` set (`docs\BUILD.md`), then `tests\smoke.ps1`/`build\gpu_vulkan_service_test.ps1`: `wai-cli devices` shows `Vulkan0`, `wai-cli generate ...` (backend Auto or `--backend vulkan --device vulkan0`) | `docs\TEST_RESULTS.md` §3 Тест 3 / §9 |
| 4 | GUI crash mid-generation | start job, kill `WallpaperAI.exe`, let job finish, relaunch GUI | `docs\TEST_RESULTS.md` §4 |
| 5 | Worker crash | kill `WallpaperAIInferenceWorker.exe`, check service, Restart worker | `docs\TEST_RESULTS.md` §5 |
| 6 | Scheduled generation | create schedule, run now and/or wait for due time | `docs\TEST_RESULTS.md` §6 |
| 7 | Wallpaper application | generate, Apply as wallpaper, inspect desktop/registry | `docs\TEST_RESULTS.md` §7 |
| 8 | Windows startup | install service/agent, reboot, sign in, check SCM + agent | `docs\TEST_RESULTS.md` §8 |
| 9 | Quiet mode, CPU cores, presence/full-power, user switch, tray | quiet vs boosted job policy lines, worker affinity mask, simulated user switch, tray icon/click/menu, hidden `--autostart` client | `docs\TEST_RESULTS.md` §9 |
| 10 | Offline operation | disconnect network, generate from local model | `docs\TEST_RESULTS.md` §10 |

Rules: a scenario is only marked PASS when actually executed with evidence; if
the environment lacks required hardware/conditions it is marked NOT TESTED with
the reason.

## 6. Vulkan GPU generation

Prerequisites: a Vulkan-capable GPU/driver (`vulkaninfo --summary` lists it) and
`engines\vulkan` staged from a Vulkan SDK build:

```powershell
$env:VULKAN_SDK = 'D:\opencode\vulkan\sdk_final'
$env:PATH = "$env:VULKAN_SDK\Bin;$env:PATH"
.\scripts\build_engine.ps1 -Backends vulkan -Jobs 2
.\scripts\build.ps1 -Backends cpu,vulkan -SkipEngine -SkipTests   # restage dist + installer
```

Check the engine directly (bypassing the app):

```powershell
.\engines\vulkan\sd-cli.exe --list-devices
.\engines\vulkan\sd-cli.exe -m .\models\stable-diffusion-v1-5-Q4_0.gguf `
  -p "a red apple on a wooden table, still life photo" -W 512 -H 512 `
  --steps 8 --seed 42 --backend vulkan0 -o .\build\vulkan_cli_512.png
```

Through the service: start `WallpaperAIService --console` with an isolated
`WALLPAPER_AI_HOME`/`WALLPAPER_AI_DATA_DIR` (hard-link the model into
`<data>\models\`), then `wai-cli devices` should list `vulkan0` (`Vulkan0 —
NVIDIA GeForce RTX 4060 (… GiB free of … GiB)`), and a job with backend Auto
(no `--backend`) or `--backend vulkan --device vulkan0` should complete with
history `backend: "vulkan"`. `build\gpu_vulkan_service_test.ps1` automates the
service run (Auto 128×128, Auto 512×512/8 steps, quiet 128×128) and samples
`GET_APP_METRICS` + `nvidia-smi`. On this VM the Windows PDH GPU Engine counter
does not see Vulkan processes, so the service's `gpu_percent` comes from the
NVML fallback (device-wide) with a matching `gpu_note`.

Installed service (SCM, LocalSystem session 0): log in to the console desktop
and run the monitor script `build\installed_gpu_verify.ps1` (creates a
512×512/8-step job through `wai-cli` and samples `nvidia-smi`, worker CPU and
`GET_APP_METRICS`). Expect the worker process in session 1 with the service as
parent, `nvidia-smi` utilization rising and VRAM around 3.5–4.3 GiB, history
`backend: "vulkan"`, and the service log showing `Inference worker process
started in interactive user session 1` and real device VRAM
(`7267/8171 MB free VRAM`, not host RAM). On this GPU-PV VM a worker running in
session 0 exposes only the CPU device; the runner and `Engine::load` then fail
a GPU job with a clear error instead of silently using the CPU (verify with a
SYSTEM scheduled task running
`WallpaperAIInferenceWorker.exe --probe <model> --engine-dir <install>\engines\vulkan`,
which should exit 1 with `No vulkan device is available in this process session`).

## 7. LoRA, desktop fit, schedule backend/LoRA overrides and pre-run conditions

`build\feat2_live_test.ps1` runs a live console service in an isolated data
directory (`build\feat2_data`, model hard-linked) and checks, with real
generations:

1. LoRA library API: `GET_LORAS`, invalid imports rejected (`not_found`,
   unsupported extension, < 4 KB), `IMPORT_LORA` copies the file into
   `<data>\loras`, re-import does not duplicate, `REMOVE_LORA` deletes the file
   and strips references; unknown/removed LoRA ids are rejected before
   enqueueing; `settings.default_loras` applies to a scheduled job that does
   not override the adapters (GUI/agent manual jobs also start from it) and is
   cleaned up on removal.
2. Real Vulkan generations (512×512, 8 steps, fixed seed): baseline, one LoRA
   (`--lora <id>:1.0`), two LoRAs (`--lora <id>:0.5 --lora <id2>:0.35`). The
   outputs with LoRA(s) must differ from the baseline at the same seed; the
   used records become `ready`; job params carry the resolved absolute paths and
   weights. The test adapters are supplied from
   `C:\Users\user\AppData\Local\Temp\opencode\lcm-lora-sdv1-5.safetensors`
   (LCM-LoRA for SD 1.5 from huggingface.co; not shipped).
3. Desktop fit: `--fit --upscale --target-width 1280 --target-height 720` →
   PNG exactly 1280×720; `--fit --upscale` without target → exactly the
   service's desktop resolution (1366×768 on the test VM); `--fit` without
   upscale → native 512×288 centre crop; a larger source with `--fit` is
   downscaled to the exact target.
4. Scheduler: interval schedules created via `create-schedule` fire from the
   real service loop; one with `backend: "cpu"` and `loras: []` runs on CPU
   (while the global setting prefers Vulkan) with no adapters; one with
   `backend: "vulkan"` and a LoRA override runs on Vulkan with that LoRA and
   weight; a `require_locked: true` schedule on the unlocked desktop enqueues
   nothing and logs the deferral reason; an overdue schedule (next_run backdated
   in `wallpaper.db` to 20 minutes ago) with an impossible free-RAM condition
   is skipped after the grace window with a warning log and no job.
5. Not covered live: the physical locked→unlocked desktop transition (lock
   trigger and `require_locked` passing) — see `docs/LIMITATIONS.md`.

## 8. Installed-service verification and GUI checks

Prerequisites: build `dist` with `scripts\build.ps1 -Backends @('cpu','vulkan')
-SkipEngine` in a shell with `VULKAN_SDK=D:\opencode\vulkan\sdk_final`, and for
the isolated console run make sure no installed `WallpaperAI*` service, agent,
GUI or worker is running (they would own `\\.\pipe\WallpaperAI`; stop the
installed service with an elevated `Stop-Service WallpaperAIService` and kill
leftover `WallpaperAI.exe`/`WallpaperAIUserAgent.exe`).

1. Reinstall elevated: `build\feat2_install.ps1` (via `build\elev_run.ps1`)
   runs `uninstall-app.ps1`, installs `dist\WallpaperAI-Setup.exe` silently and
   checks service state/session, binary hashes against `dist`, no model/LoRA
   files in the install dir, Event Log source, `Run` entries and that the user
   model/DB are preserved (`build\feat2_install_result.txt`).
2. Start installed clients in the interactive session: run
   `build\feat2_start_clients.ps1` (non-elevated) — the agent and GUI start in
   session 1 and `\\pipe` clients poll the service concurrently.
3. `build\feat2_installed_verify.ps1` (non-elevated; uses the built
   `target\release\examples\wai-cli.exe`, the same binary shipped as
   `dist\WallpaperAI\tools\wai-cli.exe`) imports
   the test LoRA twice, runs baseline / one-LoRA / two-LoRA / LoRA+fit+upscale
   jobs through the installed LocalSystem service while sampling `nvidia-smi`
   and the worker process (session 1, service as parent), checks distinct image
   hashes, exact 1366×768 fit output, the ProgramData log line about the
   interactive-session worker, and finally removes the test adapters and
   restores settings (`build\feat2_installed_verify.txt`). Thresholds: GPU
   utilization > 0 % and observed VRAM > 2000 MB for every job.
4. GUI screenshots: `build\feat2_gui_shot.ps1 -Out build\<name>.png
   [-Clicks "x,y;..."] [-Wheel "x,y,delta;..."]` pins the installed window to
   20,10, optionally clicks/scrolls inside the client area and captures
   1136×703. Inspect the PNGs for the Generate page (prompt, negative prompt
   second, collapsed/expanded “Size & settings”), Schedules form (backend,
   model, LoRA override, pre-run conditions), Settings LoRA/Generation
   defaults/Quiet mode sections, and an end-to-end GUI Generate job
   (`build\feat2_gui_*.png`, `build\feat2_gui_jobs.json`,
   `build\feat2_gui_history.json`).
5. IPC client transport: `crates\wallpaper-ipc\src\transport.rs` retries
   `ERROR_PIPE_BUSY` (231) every 20 ms for up to 3 s. Verify by having the
   installed agent and GUI polling while running repeated `wai-cli status` /
   verify calls; there must be no spurious `os error 231` or “service
   unavailable” failures (lived through the installed verification and GUI
   generation above).
