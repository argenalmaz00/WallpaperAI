# Testing

This file explains how to run the tests yourself. Results of the old Slint-era
acceptance run were archived in `docs/TEST_RESULTS.md`, which was removed with
the old launcher; only a short notice remains there.

## 1. Rust unit tests

```powershell
cargo test --workspace --lib
cargo test -p wallpaper-service --bin WallpaperAIService
cargo test -p wallpaper-gui --bin WallpaperAI
```

`wallpaper-core` covers settings/defaults and the resource fields, CPU core
mask parsing/formatting, quiet core selection, loading old settings files
(including ignoring legacy `random_categories` / `random_custom_prompts` keys
and dropping them on save), `default_loras` sanitisation,
`language`/`history_limit` sanitisation, LoRA/model binding CRUD in SQLite,
old schedule params, legacy schedule migration (`mode: "random"` → `interval`,
`custom_prompt`/`categories` → fixed prompt or `prompt_list`, legacy keys
never serialized back), schedule prompt-list validation and `prune_history`
(22 tests); `wallpaper-inference` covers `plan_fit` (downscale, native crop
without upscaling, no upscale for larger sources) and the Lanczos3 desktop fit
(5 tests); `wallpaper-ipc` covers protocol/transport helpers (3 tests);
`wallpaper-scheduler` covers next-run computation, seasonal fallback and
fixed/random prompt-list selection with entry negative prompts plus
`evaluate_conditions` (16 tests); the service binary tests cover
backend-monitor helpers (2 tests), `schedule_params` per-schedule
backend/model/LoRA/condition overrides and negative prompt precedence
(entry > schedule > global), schedule validation and runner/state logic
including worker restart, VRAM precheck and notification selection (22 tests).
The workspace test run has 78 tests (agent 10, core 22, inference 5, IPC 3,
scheduler 16, service 22).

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
- Backend monitor: always-visible, always-expanded bottom panel ("Backend
  monitor" header plus metrics line, no collapse/hide toggle), driven by
  `GET_APP_METRICS` (`wai-cli raw build\req_app_metrics.json` with
  `{"cmd":"GET_APP_METRICS"}`), showing the service/worker PIDs, CPU %, RAM
  (working set/private), disk usage and read/write KB/s, and GPU %. With a GPU
  engine (`engines\vulkan`, backend resolves to `vulkan`) the service first uses
  the PDH GPU Engine counter and, if Windows does not track the worker process
  there (it returns 0.0%), falls back to NVML device-wide utilization
  (`gpu_note = "NVML device-wide GPU utilization ..."`). See
  `docs\TEST_RESULTS.md` §9 and §11.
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
| 2 | CUDA generation | Build/stage `engines\cuda` with CUDA Toolkit 12.9.1 (`scripts\build_engine.ps1 -Backends cuda`, `WAI_CUDA_ARCHITECTURES` default `89-real;89-virtual`). On a machine with a working CUDA driver, select `--backend cuda` or Auto. On this Hyper-V GPU-PV VM CUDA still fails to initialize (`cuInit=2`, 0 devices), so real CUDA kernels are **NOT TESTED** here; the installed CUDA engine is probed and, when it exposes no CUDA device, CUDA/Auto jobs fall back to Vulkan and record the actual backend (`build\feat5_installed_verify.ps1`) | `docs\TEST_RESULTS.md` §13 (and §3 Тест 2 / §12) |
| 3 | Vulkan generation | Build/stage `engines\vulkan` with `VULKAN_SDK` set (`docs\BUILD.md`), then `tests\smoke.ps1`/`build\gpu_vulkan_service_test.ps1`: `wai-cli devices` shows `Vulkan0`, `wai-cli generate ...` (backend Auto or `--backend vulkan --device vulkan0`); 1920×1080 through the installed service: `build\feat4_installed_verify.ps1` | `docs\TEST_RESULTS.md` §3 Тест 3 / §9 / §12 |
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

## 6b. CUDA engine (build, probe, runtime fallback)

Prerequisites: NVIDIA CUDA Toolkit 12.9.1 installed (on the test machine
`C:\Program Files\NVIDIA GPU Computing Toolkit\CUDA\v12.9`, `nvcc` 12.9.86,
`CUDA_PATH`/`CUDA_PATH_V12_9` set, `%CUDA_PATH%\bin` on `PATH`) and MSVC Build
Tools. `WAI_CUDA_ARCHITECTURES` overrides the GPU architecture list (default
`89-real;89-virtual` = RTX 40xx Ada SASS + PTX).

```powershell
$env:CUDA_PATH = 'C:\Program Files\NVIDIA GPU Computing Toolkit\CUDA\v12.9'
$env:PATH = "$env:CUDA_PATH\bin;$env:PATH"
# clean build: 209 .cu TUs, ~625 ninja targets; ~tens of minutes
# (set WAI_CUDA_CUTLASS=0 to drop the CuTe/CUTLASS TUs: 167 .cu TUs; needed
# on the 8 GB test VM where cute_attention.cu makes cicc run out of memory)
$env:WAI_CUDA_CUTLASS = '0'
.\scripts\build_engine.ps1 -Backends cuda -Jobs 2      # or -Jobs 1 on low-RAM machines
# staged: engines\cuda\{stable-diffusion.dll, cudart64_12.dll, cublas64_12.dll,
#          cublasLt64_12.dll, sd-cli.exe, sd-server.exe, vocab_data\*.bin}
```

Check the engine manually (in an interactive user session on this GPU-PV VM;
the CUDA driver only initializes in an interactive session):

```powershell
.\engines\cuda\sd-cli.exe --list-devices
.\target\release\WallpaperAIInferenceWorker.exe --probe-devices .\engines\cuda
# expected on this VM: no CUDA device is listed (cuInit=2 / 0 devices); a real
# NVIDIA machine with working CUDA lists CUDA0 NVIDIA GeForce RTX 4060 ...
```

Runtime fallback through the service (`scripts\build.ps1 -Backends
cpu,cuda,vulkan -SkipEngine`, elevated reinstall `build\feat5_install.ps1`,
then `build\feat5_installed_verify.ps1`):

- with `engines\cuda` installed but no usable CUDA device in the active
  session, `auto` and `--backend cuda` jobs complete on Vulkan;
  `params.backend` keeps the requested value, history `backend` and the GUI
  toast show the actual engine (`vulkan`), and the service log contains
  `CUDA inference engine is installed but exposes no usable CUDA device in the
  active session; using the 'vulkan' engine instead`;
- `wai-cli devices` lists the Vulkan device (`vulkan0`) and must not list a fake
  `cuda0` device;
- the CUDA usability probe result (including negative) is cached for 30 s in
  `AppState.cuda_probe_cache`; unit tests cover
  `pick_backend_skips_cuda_without_a_visible_cuda_device` and related cases;
- on a machine where the CUDA engine probe reports a `cuda` device, the same
  engine is used directly (not executed on the test VM).

## 7. LoRA, desktop fit, schedule backend/LoRA overrides and pre-run conditions

`build\feat2_live_test.ps1` runs a live console service in an isolated data
directory (`build\feat2_data`, model hard-linked) and checks, with real
generations:

1. LoRA library API: `GET_LORAS`, invalid imports rejected (`not_found`,
   unsupported extension, < 4 KB), `IMPORT_LORA` copies the file into
   `<data>\loras` by default; with `copy_to_library: false` (or
   `wai-cli import-lora <path> --in-place`, same for `import-model`) the source
   path is registered in place, nothing is copied into the library folder, and
   removing the record leaves the original file; re-import does not duplicate,
   `REMOVE_LORA` deletes copied files and strips references; unknown/removed
   LoRA ids are rejected before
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

## 8. Installed-service verification, RDP session selection and GUI checks

Prerequisites: build `dist` with `scripts\build.ps1 -Backends @('cpu','vulkan')
-SkipEngine` in a shell with `VULKAN_SDK=D:\opencode\vulkan\sdk_final`, and for
the isolated console run make sure no installed `WallpaperAI*` service, agent,
GUI or worker is running (they would own `\\.\pipe\WallpaperAI`; stop the
installed service with an elevated `Stop-Service WallpaperAIService` and kill
leftover `WallpaperAI.exe`/`WallpaperAIUserAgent.exe`). Unit tests:
`cargo test --workspace --lib` plus `cargo test -p wallpaper-service --bin
WallpaperAIService --release` and `cargo test -p wallpaper-gui --bin WallpaperAI
--release` (the bin targets include the session-restart and GUI logic tests).

1. Reinstall elevated: `build\feat3_install.ps1` (via `build\elev_run.ps1`)
   runs `uninstall-app.ps1`, installs `dist\WallpaperAI-Setup.exe` silently and
   checks service state/session, binary hashes against `dist`, no model/LoRA
   files in the install dir, Event Log source/events, `Run` entries and that the
   user model/DB are preserved (`build\feat3_install_result.txt`,
   `build\feat3_install_setup.log`).
2. Start installed clients in the interactive session: run
   `build\feat2_start_clients.ps1` (non-elevated) — the agent and GUI start in
   session 1 and `\\pipe` clients poll the service concurrently.
3. `build\feat3_installed_verify.ps1` (non-elevated; uses `wai-cli`, WTS,
   `nvidia-smi` and `ExtractIconEx`) must report **32 passed, 0 failed**
   (`build\feat3_installed_verify.txt`):
   - the service is `Running` in session 0, while the active user session is
     the RDP session 1 (`qwinsta`: `>rdp-tcp#0 user 1 Active`, `console 2
     Connected` with no user); `wai-cli status` must show `active_session = 1`,
     `active_user = user`, and `wai-cli devices` must list `Vulkan0` from the
     cross-session probe;
   - `ExtractIconEx` must return 2 icons (non-zero large/small) for
     `WallpaperAI.exe`, `WallpaperAIService.exe`, `WallpaperAIUserAgent.exe`,
     `WallpaperAIInferenceWorker.exe` and `WallpaperAI-Setup.exe`;
   - a 512×512 Vulkan baseline job must complete with history
     `backend = "vulkan"`, the worker must run in session 1 as a child of the
     session-0 service (`status.worker.session_id = 1`), and `nvidia-smi`
     sampled during the job must show real GPU utilization > 0 and VRAM
     > 2000 MB (observed: 87 %, 4090 MB);
   - killing the worker (pid in session 1) in the middle of a long job must
     leave the service alive, respawn a new worker in session 1 within a few
     seconds (`status.worker.session_id = 1`, `restarts` incremented), end the
     killed job as `interrupted` (not stuck `running`), complete a following
     128×128 Vulkan job on the new worker, and log `Inference worker process
     started in interactive user session 1` after the kill.
4. GUI screenshots: `build\feat2_gui_shot.ps1 -Out build\<name>.png
   [-Clicks "x,y;..."] [-Wheel "x,y,delta;..."]` moves the installed window to
   20,10 with `HWND_NOTOPMOST` (it must never pass `HWND_TOPMOST`; the window
   must not have `WS_EX_TOPMOST` before or after the helper runs, see
   `docs\TEST_RESULTS.md` §12), optionally clicks/scrolls inside the client
   area and captures the window (`CopyFromScreen`, falling back to
   `PrintWindow(hwnd, hdc, PW_RENDERFULLCONTENT)` when the screen BitBlt fails
   with `ERROR_INVALID_HANDLE` in a remote session). Inspect:
   - default 1120×664 client window: Backend monitor visible and expanded from
     the first frame (`Backend monitor` header plus metrics line, no
     `click to show resource usage`/`click to collapse` label), all button
     captions fully visible, app icon in the title bar (current example:
     `build\ui_test\shots\final_v2_01_startup_ru.png`; `build\feat3_gui_default.png`
     in §11 predates the always-expanded strip);
   - the monitor has no collapse/hide control: clicking its header leaves the
     metrics visible, and long values wrap inside the panel instead of
     collapsing it;
   - resizing the window (e.g. `SetWindowPos` to 1320×700 → client 1304×661)
     reflows the preview, prompt fields, buttons and monitor across the wider
     client (`build\feat3_gui_large.png`); the window style has
     `WS_THICKFRAME | WS_MAXIMIZEBOX | WS_MINIMIZEBOX`, and
     `WM_GETMINMAXINFO` reports min track 1016×639 (1000×600 client);
   - an extracted icon (`ExtractIconEx` → PNG) and `assets\wallpaperai-256.png`
     match the title-bar artwork; `assets\wallpaperai.ico` contains 9 entries
     from 16 to 256 px at 32 bpp.
5. IPC client transport: `crates\wallpaper-ipc\src\transport.rs` retries
   `ERROR_PIPE_BUSY` (231) every 20 ms for up to 3 s. Verify by having the
   installed agent and GUI polling while running repeated `wai-cli status` /
   verify calls; there must be no spurious `os error 231` or “service
   unavailable” failures (lived through the installed verification and GUI
   generation above).

Not covered live (see `docs\LIMITATIONS.md` and `docs\TEST_RESULTS.md` §11.5):
live logoff / RDP disconnect-reconnect / second user session (the 5 s session
ticker is covered by `worker_restart_follows_interactive_session_liveness`),
idle-worker kill detection, real CUDA kernels, physical lock/unlock, DPI scaling
and multi-monitor layouts.

## 9. Installed-service regression checks for 1920×1080 Vulkan, CUDA fallback and non-topmost window (§12–§13)

Prerequisites: release `dist` built with `scripts\build.ps1 -SkipEngine
-Backends @('cpu','vulkan')` for the §12 baseline, or
`-Backends @('cpu','cuda','vulkan')` for the §13 build that ships
`engines\cuda`; then elevated `build\feat4_install.ps1` / `build\feat5_install.ps1`
(via `build\elev_run.ps1`) to reinstall `dist\WallpaperAI-Setup.exe` the same
way as `feat3_install.ps1` and compare installed hashes with `dist`
(`build\feat4_install_result.txt` / `build\feat5_install_result.txt` and
`build\feat4_install_setup.log` / `build\feat5_install_setup.log`).

For the §13 build, `build\feat5_installed_verify.ps1` repeats this verification
and additionally checks the installed `engines\cuda` files against `dist`, that
`wai-cli devices` lists only the Vulkan device (no fake `cuda0`), that a
1920×1080 job on the 7.8 GB test VM is refused by the conservative RAM
pre-flight before the engine starts, that a real Vulkan 1280×720 job completes
with GPU load, that both an explicit `--backend cuda` 1280×720/8-step job and an
`auto` job complete with history `backend = "vulkan"` and real GPU load while
the log records
`CUDA inference engine is installed but exposes no usable CUDA device in the
active session; using the 'vulkan' engine instead (the job history records the
actual backend)`, and that the GUI is still non-topmost
(`build\feat5_installed_verify.txt`, PNGs `build\feat5_*.png`; 38 checks). The
1920×1080 Vulkan generation through the installed service was verified in §12 on
the 16 GB configuration and was not repeated on this 7.8 GB run.

1. `build\feat4_installed_verify.ps1` (non-elevated, user session 1; uses
   `wai-cli`, `nvidia-smi`, Win32 `GetWindowLongPtr`) must report 0 failed
   (`build\feat4_installed_verify.txt`):
   - a 1920×1080 / 20-step `--backend vulkan` job completes through the
     installed LocalSystem service, produces a 1920×1088 PNG (the engine
     aligns 1080 to its 64-pixel grid; `jobs.params` keeps 1920×1080) and
     history `backend = "vulkan"`, with `nvidia-smi` showing real GPU
     utilization > 0 and peak VRAM > 4000 MB (observed 99 %, 5363 MB); the job
     error must not contain the old "Not enough free GPU memory" pre-flight
     refusal;
   - a job with `--backend cuda` completes with `params.backend = "cuda"`,
     history `backend = "vulkan"` (actual engine, not the requested label),
     real GPU load and a 1280×704 PNG (requested 1280×720), and the service log
     contains
     `CUDA inference engine is not installed; using the 'vulkan' engine instead`;
   - the GUI window has `WS_EX_TOPMOST` clear after launch and still clear
     after the fixed screenshot helper `build\feat2_gui_shot.ps1 -Out
     build\feat4_gui_notopmost.png` runs.
2. Direct engine measurement (evidence for the tiling change):
   `engines\vulkan\sd-cli.exe` at 1920×1080, 20 steps, seed 42 with and without
   `--vae-tiling` (`build\vulkan_1080p_test.log` / `build\vulkan_1080p_notile.log`);
   tiling avoids the failed ~4.8 GB full-frame decode allocation.
3. Unit coverage added in §12: `runner::tests::vram_precheck_allows_1080p_with_resident_model`,
   `state::tests::backend_candidates_fall_back_from_cuda_only` and
   `engine::tests::vae_tiling_enabled_for_quiet_and_large_gpu_outputs`.

Not covered: real CUDA kernel execution (the CUDA engine is built and shipped,
but the driver in this Hyper-V GPU-PV VM still fails `cuInit` with error 2);
see `docs\LIMITATIONS.md` and `docs\TEST_RESULTS.md` §13.

## 9b. Quiet/background native toast notification tests (20.12.2026)

Native Windows 11 toast notifications (`toast.rs`, `Windows.UI.Notifications`)
for quiet/background generation are covered without starting generation:

- `cargo test --workspace` runs the unit tests: `wallpaper-core`
  `types::tests::background_predicate_selects_quiet_and_background_jobs_only`,
  service `state::tests::notification_job_prefers_active_background_and_skips_manual_foreground`
  and `runner::tests::completion_notify_is_gated_to_quiet_and_background_jobs`,
  and agent `toast::tests::status_and_progress_render_live_stage_and_steps`,
  `quiet_and_background_jobs_get_distinct_titles`,
  `progress_toast_xml_contains_progress_binding_and_cancel_action`,
  `prompt_is_cleaned_and_truncated_on_char_boundaries`,
  `notification_data_carries_bound_values_and_sequence`,
  `toast_action_uri_is_parsed_and_validated`,
  `production_config_uses_sibling_gui_and_protocol_handler` and
  `shortcut_roundtrip_stores_and_reads_aumid` (58 tests total in the workspace
  test run). These verify that only quiet/background jobs are reported for
  notifications, completion balloons are gated to the same jobs, manual
  foreground GUI jobs are ignored, status/progress text and ToastGeneric XML
  are built from live `Job` fields, `NotificationData` carries the bound
  `progressValue`/`progressStatus` and sequence number, toast activation URIs
  are strictly validated, and a `.lnk` shortcut stores/reads
  `System.AppUserModel.ID`.
- Real native-toast probe (synthetic `Job` data only; it never contacts the
  service, never submits generation, never touches the wallpaper and uses a
  separate probe AUMID/protocol so production registration is untouched):

```powershell
cargo build -p wallpaper-agent --example toast_probe
python build\notify_verify.py
```

  `build\notify_verify.py` launches `target\debug\examples\toast_probe.exe`
  with a synthetic quiet sampling job (prompt, step 7/20, 5.3 s elapsed) and a
  synthetic queued job, verifies a real Windows Shell toast becomes visible
  (`Windows.UI.Core.CoreWindow`, `WindowFromPoint` at the bottom-right Cancel
  button), live progress updates via `UpdateWithTagAndGroup` are applied,
  performs a real `mouse_event` click on the native Cancel button, verifies the
  toast is dismissed, the registered probe protocol handler receives
  `wallpaperai-toastprobe:cancel/probe-job-1`, the probe handles
  `NotificationNotFound` and exits after removing the toast via
  `RemoveGroupedTagWithId`. The queued run checks the `Background generation`
  title, `value=indeterminate`/`Waiting in queue` binding, visibility, and
  removal on `sync(None)` without any click. It writes
  `build\ui_test\toast_verify.json` and screenshots
  `build\ui_test\shots\420_toast_progress.png` ..
  `423_toast_queued_hidden.png`. In the recorded run all 14 checks passed.
- Manual check with real generation (not run by the automated UI test):
  with the installed service and agent running, notifications enabled and the
  Start Menu shortcut carrying `WallpaperAI.Desktop`, right-click the tray icon
  → `Generate quiet` (or wait for a scheduled/idle/lock background job). The
  Windows system toast should appear in the bottom-right with title
  (`Wallpaper AI - Quiet generation` / `Background generation`), prompt, live
  status and progress; click the native `Cancel` button and verify the job moves
  to cancelling/stopped (and `wallpaperai:cancel/<job_id>` is handled by
  `WallpaperAIUserAgent.exe --toast-action`). Clicking the toast body should
  open the GUI. Launching ordinary generation from the open GUI window should
  show no toast. Turning notifications off in Settings should suppress the
  toast. Because the isolated UI test suite never triggers generation, this
  real end-to-end path is **NOT TESTED** automatically; see
  `docs\TEST_RESULTS.md` §17 and `docs\LIMITATIONS.md`.

## 10. Isolated click-through UI test suite (`build\ui_test`)

An isolated, scripted UI test that walks every GUI screen and verifies each
action without ever starting image generation lives in `build\ui_test`
(see `build\ui_test\README.md`). It launches the installed binaries with
`WALLPAPER_AI_DATA_DIR` pointing at `build\ui_test\data`, keeps the production
service stopped, drives the GUI with window messages (`PostMessage`) and real
`SendInput` for the title-bar close button, takes `PrintWindow` screenshots and
checks the database, `wai-cli` output, files and wallpaper registry after every
step. `build\ui_test\results.jsonl` is the machine-readable log
(`ts, id, name, status, detail, evidence`); the full report is in
`docs\TEST_RESULTS.md` §14 (initial run, 149 rows) and §15 (fixes and targeted
re-verification, rows `R1`–`R9`; total 158 rows: 148 PASS, 10 historical FAIL
kept as the pre-fix record). All six UI defects found by the initial run
(history search with no matches, History `Show` navigation, restore previous
wallpaper, `Restart worker` respawn, ghost row after removing the last job,
close-to-tray) plus the three observations (CUDA-fallback `WARN` spam, idle
worker stage `unknown`, 8-KB LoRA shown as `0 MB`) were fixed in source, the
release build was regenerated with the CUDA engine rebuild
(`WAI_CUDA_CUTLASS=0`, `-Jobs 1`, `scripts\build_engine.ps1 -Backends cuda`;
see §6b), reinstalled elevated, and re-verified in isolation. The installer
copy script (`scripts\install-app.ps1`) now clears the target directory so
`engines\engines` cannot reappear.

Run order used on 20.12.2026: `prod_baseline.py` → `start_iso_service.py` →
`start_iso_gui.py` → scripts `s1.py`–`s129.py` (stateful, in order) →
cleanup/registry restore → `start_service_elev.ps1` → production service,
agent and GUI verification. Generation-dependent paths (`Generate`,
`Regenerate`, schedule `Run`, job `Retry`, `Cancel` active, idle/lock
auto-generation) are intentionally NOT exercised by this suite.

Targeted re-verification after the fixes (isolated profile, no generation):
fresh service status shows `stage: idle` (`fix_verify1.py`); 8-KB LoRA shows
`8 KB` (`fix_verify1b.py`); safe model validation followed by `Restart worker`
respawns a new live worker pid with `stage=idle, restarts=1, last_error=None`
(`fix_verify2b.py`); History no-match search clears the list and clearing the
query restores it, `Show` opens Generate with the preview, `Apply` + Settings
`Restore` returns the registry to the production wallpaper path and
`TranscodedWallpaper` to the production baseline (`fix_verify3.py`); removing
the last synthetic completed job leaves `No jobs yet.` (`fix_seed_job.py` +
`fix_verify3.py`); the CUDA-fallback `WARN` appears once in the service log
and stays at one across repeated status polls (`fix_verify_warn.py`); a real
mouse click on the title-bar X hides the window while the process stays
alive, a second launch re-shows the same window, and `Quit` exits cleanly
(`fix_verify_close_b.py`).

## 11. Localization, Save image, red Delete, retention limit and monitor checks (20.12.2026, no generation)

These checks exercise the Russian/English UI, Save image native dialog, red
danger Delete styling, history retention and the always-visible Backend monitor
without triggering generation. They use the isolated profile
`build\ui_test\data` (`WALLPAPER_AI_DATA_DIR`), keeping the production service
stopped while the isolated service owns `\\.\pipe\WallpaperAI`, then restart
the production service afterwards. Results and evidence are recorded in
`docs\TEST_RESULTS.md` §18.

Prerequisites / isolation:

```powershell
# stop the installed WallpaperAIService elevated, then:
python build\ui_test\start_iso_service.py   # wipes build\ui_test\data and starts isolated service
python build\ui_test\final_seed.py          # draws 3 synthetic PNG fixtures + inserts 3 history rows
python build\ui_test\start_iso_gui.py       # launches installed GUI against isolated data
```

`final_seed.py` never generates: it draws 640×360 PNGs
(`build\ui_test\data\images\fixture-final-{1,2,3}.png`) with PIL and inserts
`final-hist-1..3` / `final-job-1..3` rows directly into the isolated SQLite DB.
After the checks kill the isolated GUI/service pids from
`build\ui_test\test_gui.pid` / `test_service.pid` and restart production with
the elevated `build\notify_start_service.ps1`.

Checks:

- **Automatic language from Windows display language.** On the ru-RU test
  machine `settings.json` initially has no `language` field; the isolated
  service reports `language="auto"`, and the GUI launches in Russian
  (`final_v2_01_startup_ru.png`): sidebar/pages, Settings labels, Save image,
  monitor header, prompts/buttons. Open Settings and verify the Language
  selector (`Auto`/`English`/`Русский`), the `History image limit` field
  (default `100`) and `final_v2_02_settings_ru.png`.
- **History rows/Save image/Delete style in Russian.** Open History
  (`final_v2_03_history_ru.png`): each row has Apply / Show / Save image /
  Delete; Delete is red danger (dark-theme fill sampled RGB `255,107,107`), and
  the monitor strip at the bottom is visible/expanded on every page. Click a
  row's `Show` (no generation) to load the fixture into Generate
  (`final_v2_04_preview_ru_oldest.png`), click `Save image` under the preview:
  the native dialog title is `Сохранить изображение обоев`; type a path via the
  filename edit (`Edit` control id 1001) and press Save (`Button` id 1) with
  `SendMessageW`/`PostMessage`, then compare the saved copy SHA-256 with
  `fixture-final-1.png` (`final_v2_preview_saved.png`). Repeat from History row
  Save image for `fixture-final-3.png` and cancel/confirm the dialog; the
  History-saved copy must match the source SHA-256
  (`final_v2_history_saved.png`). `final_save_cancel.py` covers the Russian
  dialog Cancel path (`IDCANCEL` id 2): dialog title `Сохранить изображение
  обоев`, buttons `Со&хранить`/`Отмена`, after click no dialog remains, no new
  files, DB still 3 rows and all three fixture images intact
  (`build\ui_test\final_save_cancel.log`).
- **Switch to English and set retention limit 2.** In Settings choose
  `English`, replace `100` with `2`, click Save settings
  (`final_v2_06_before_save_en2.png` → `final_v2_07_settings_saved_en.png`).
  Verify `build\ui_test\data\settings.json` contains `"language": "en"` and
  `"history_limit": 2`; DB `history` has only newest `final-hist-3` and
  `final-hist-2`; oldest image `fixture-final-1.png` is gone while
  `fixture-final-2.png`/`fixture-final-3.png` remain; History refreshes to two
  rows (`final_v2_08_history_en_after_prune.png`) and Generate clears the
  preview because its file was deleted
  (`final_v2_09_generate_after_prune.png`). The monitor remains expanded in
  English.
- **English Save image and Delete.** In English History, Save image opens the
  native dialog `Save wallpaper image` and the saved copy matches
  `fixture-final-3.png` SHA-256 (`final_v2_history_saved.png`). Delete (red) on
  the newest row removes `final-hist-3` and its file, leaving only
  `final-hist-2` and `fixture-final-2.png`; History shows one row
  (`final_v2_11_history_after_delete.png`).
- **Unit tests.** `cargo test --workspace` (EXIT=0, 65 passed) covers language
  mapping/fallback/translations (`i18n::tests::*`), settings form
  `language`/`history_limit` parsing and normalization, `prune_history` newest
  retention, settings `sanitize` defaults/clamps and localized image details.
- **No-generation rule.** Do not click Generate, Regenerate, schedule Run, job
  Retry, active-job Cancel or CLI generate during these checks. Consequently
  the `runner::complete_job` pruning call after a real job is not exercised
  here (covered by code and the `prune_history` unit test only), and real
  generated-image save paths are not exercised; see `docs\LIMITATIONS.md`.

## 12. Schedules redesign and Generate prompt — verification cases (to be run)

Planned isolated UI verification scenarios for the Schedules page/dialog
redesign and the auto-growing Generate prompt, without image generation. These
are the checks to run; results are to be recorded in `docs\TEST_RESULTS.md`
after execution. Use the isolated profile (`WALLPAPER_AI_DATA_DIR=build\ui_test\data`,
production service stopped, isolated service + GUI via
`build\ui_test\start_iso_service.py` / `start_iso_gui.py`) and do not click
**Generate**, **Regenerate**, schedule **Run**, job **Retry** or an active
job's **Cancel**.

Run the Schedules and Generate checks at both supported window sizes — initial
1120×664 and minimum 1000×600 — and in both languages (Russian and English,
switched in Settings → Language):

- **Schedules empty state:** with no schedules in the isolated DB, the page
  shows the scheduler header (status + Pause/Resume), a primary `New schedule`
  button and the centered empty-state card with icon, explanation and a primary
  `New schedule` button; no schedule form is embedded in the page.
- **Schedules list:** with seeded schedules, the full-width scrollable list
  shows cards with name, mode badge, `Disabled` badge for disabled schedules,
  summary/next run and `Edit`/`Run`/red `Delete`; long names wrap and the list
  scrolls independently of the header.
- **Dialog open/layout:** `New schedule` opens the in-window modal overlay
  (centered panel, max width 760 px, 24 px margins); the page behind it is
  disabled, backdrop clicks do not reach the page, the body scrolls while
  header and footer stay visible, and labels/model/adapter rows wrap without
  clipped text.
- **Mode switching:** switch through all five modes and check that
  mode-specific fields appear as expected (Once: date + time; Daily: time;
  Weekly: weekdays + time; Seasonal: time + season; Interval: interval). There
  must be no separate Random timing mode tile: random generation is chosen
  only in the Prompt block. Check that model/backend/LoRA rows fit at both
  widths.
- **Prompt choice (all modes):** for Daily and Interval (and a spot check in
  another mode) switch between the fixed prompt and the random prompt list;
  add, edit and remove list entries with their own optional negative prompts,
  save, reopen and verify `prompt` / `negative_prompt` or `params.prompt_list`
  in the isolated DB/CLI; submitting an empty list or a blank entry is blocked
  client-side and the backend rejects a schedule with an empty list plus empty
  prompt (except seasonal fixed-empty fallback). Legacy schedules with
  `mode: "random"` open as Interval, and legacy `custom_prompt` / `custom:`
  categories appear migrated after load; legacy DB fields disappear from
  `params_json` after saving.
- **Cancel creation (no DB change):** open `New schedule`, fill a draft, close
  via `Cancel` and via the `X`; the dialog closes, the schedule list and the
  `schedules` table in `wallpaper.db` remain unchanged.
- **Create schedule:** create a schedule with non-default fields (mode,
  prompt/negative prompt or prompt list with per-entry negative prompts,
  size/steps, backend/model/LoRA, conditions) via
  `Create schedule`; the dialog closes, the list refreshes, a toast appears,
  and the new row's fields in the isolated DB and `wai-cli` schedule listing
  match what was entered.
- **Edit existing schedule:** open a card with `Edit`, check that fields are
  prefilled, change values and save via `Save schedule`; the dialog closes, the
  card summary updates and the DB/CLI reflect the edit. Closing with
  `Cancel`/`X` leaves the stored row unchanged.
- **Validation/IPC error inline:** submit invalid input (and an unreachable
  service case) and verify the error is shown inline above the footer in the
  dialog's language, the dialog stays open and no schedule is created.
- **Long prompt growth/scroll:** on Generate, type/paste a long prompt and
  verify the Prompt field grows smoothly from 56 px up to 120 px, then scrolls
  internally (wheel and cursor-follow) while the Negative prompt field keeps
  its fixed height and no generation starts; repeat in RU and EN at both
  window sizes.
