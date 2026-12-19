# Testing

Actual results for this delivery are recorded in `docs/TEST_RESULTS.md`. This
file explains how to run the tests yourself.

## 1. Rust unit tests

```powershell
cargo test --workspace --lib
cargo test -p wallpaper-service --bin WallpaperAIService
```

`wallpaper-core` covers settings/defaults and the resource fields, CPU core
mask parsing/formatting, quiet core selection and loading old settings files;
`wallpaper-scheduler` covers next-run computation, seasonal/random prompt
selection, etc. (14 tests). The service binary tests cover backend-monitor
helpers (GPU PDH instance-name PID matching and directory size counting; 2
tests).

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
  (working set/private), disk usage and read/write KB/s, and GPU %.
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
| 2 | CUDA generation | needs CUDA engine build + GPU; see `docs\BUILD.md` | `docs\TEST_RESULTS.md` §2 |
| 3 | Vulkan generation | needs Vulkan engine build + GPU; see `docs\BUILD.md` | `docs\TEST_RESULTS.md` §3 |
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
