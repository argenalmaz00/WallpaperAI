# Windows service and desktop agent

## Service registration

| Property | Value |
| --- | --- |
| Service name | `WallpaperAIService` |
| Display name | `Wallpaper AI Background Service` |
| Description | Local AI wallpaper generation background service: job queue, scheduler, inference worker. |
| Binary | `<install dir>\WallpaperAIService.exe` |
| Account | `LocalSystem` |
| Start type | Automatic (delayed start), `sc config ... start= delayed-auto` |
| Recovery | `restart/5000`, `restart/15000`, `restart/60000`; counter reset `86400` s; `failureflag 1` |
| IPC | Named pipe `\\.\pipe\WallpaperAI` (local only) |
| Event Log | Application log source `WallpaperAIService` (`HKLM\SYSTEM\CurrentControlSet\Services\EventLog\Application\WallpaperAIService`; `EventMessageFile` = `%SystemRoot%\Microsoft.NET\Framework64\v4.0.30319\EventLogMessages.dll`, `TypesSupported` = 7 DWORD) |

Registration is performed by:

- the installer (`installer/WallpaperAI.iss` `[Registry]` + `[Code]`),
- `scripts/install-app.ps1` (copies the staged app without models, shortcuts,
  then calls `create-backend-service.ps1`), or
- `scripts/create-backend-service.ps1` (elevated PowerShell; the dedicated script
  that creates the backend service, Event Log source and client auto-start
  entries), or
- `scripts/install-service.ps1` (thin compatibility wrapper around
  `create-backend-service.ps1`).

They run the equivalent of:

```powershell
sc.exe create WallpaperAIService binPath= "<dir>\WallpaperAIService.exe" start= delayed-auto DisplayName= "Wallpaper AI Background Service" obj= LocalSystem
sc.exe description WallpaperAIService "Local AI wallpaper generation background service: job queue, scheduler, inference worker."
sc.exe failure WallpaperAIService reset= 86400 actions= restart/5000/restart/15000/restart/60000
sc.exe failureflag WallpaperAIService 1
sc.exe start WallpaperAIService
```

`start= delayed-auto` sets the delayed-automatic flag (`sc.exe qc` shows
`AUTO_START (DELAYED)`). The service is not marked as running until `main` has
created the IPC pipe and registered the SCM status handler (`service.rs`).

The Event Log source is a registry key with `EventMessageFile` (REG_EXPAND_SZ)
pointing at the .NET Framework 4.x generic message table and `TypesSupported=7`
(DWORD). The generic DLL makes Windows render the service's inserted string as
the event message for any event ID. Both `create-backend-service.ps1` and the
Inno installer create the key before starting the service and remove it on
uninstall (`uninsdeletekey`).

## Console mode (development)

```powershell
$env:WALLPAPER_AI_HOME = 'D:\opencode\WallpaperAI'
$env:WALLPAPER_AI_DATA_DIR = 'D:\opencode\WallpaperAI\build\test_data'
$env:RUST_LOG = 'info'
.\target\release\WallpaperAIService.exe --console
```

`--console` runs the same core without the SCM dispatcher. Its formatted log
lines go to the **console (stdout)**, the per-user rotating log file
(`%LocalAppData%\WallpaperAI\logs\service.log` or `WALLPAPER_AI_LOG_FILE`), and
the Windows Application Event Log (source `WallpaperAIService`). Only one
process can own the pipe; a duplicate instance that finds the control pipe
already served logs a warning and exits without initializing state or starting
its own runner/scheduler. The SCM service writes to `%ProgramData%\WallpaperAI\logs\service.log`
and the Event Log; session 0 has no attached console, so stdout simply has no
reader there.

## Process lifecycle

1. SCM starts the process with no arguments. The Tokio runtime (3 worker
   threads) is created after reporting `SERVICE_START_PENDING`.
2. `AppState` is loaded: settings, SQLite database, model directory, monitor
   cache, worker metadata. Logs go to `%ProgramData%\WallpaperAI\logs\service.log`
   (rotating), stdout and the Windows Application Event Log (`WallpaperAIService`).
3. The named-pipe accept loop starts; the scheduler/idle/rotation background
   loop starts; the service reports `SERVICE_RUNNING`.
4. On `SERVICE_CONTROL_STOP`/`SHUTDOWN`, the service signals the worker to
   shut down, marks an in-flight job as interrupted (so it can be retried),
   releases the SCM stop event, and reports `SERVICE_STOPPED`.
5. On `SERVICE_CONTROL_SHUTDOWN` the same shutdown path is used.

The inference worker (`WallpaperAIInferenceWorker.exe`) is spawned lazily or
on demand by the runner. An unexpected worker exit during a job marks the job
`interrupted` and respawns the worker after a 1500 ms backoff in the user
session; otherwise a dead worker is replaced before the next job/probe or via
"Restart worker" in the GUI / `wai-cli restart-worker`. A 5 s ticker restarts
the worker if the interactive user session it ran in disappears. Worker
restarts increment `worker.restarts` and never terminate the service.

When the SCM service (LocalSystem, session 0) starts the worker while a user is
signed in to an active interactive user session (WTS session enumeration
prefers an active RDP/console user session over an empty console session), the
worker and short-lived device probes are created in that interactive user
session using
`WTSQueryUserToken`/`DuplicateTokenEx`/`CreateProcessAsUserW`
(`crates\wallpaper-service\src\winsession.rs`), with stdin/stdout pipes back to
the service. This is needed on the Hyper-V GPU-PV test VM, where the Vulkan
driver exposes the GPU only inside the interactive session; the worker then
really uses `Vulkan0` instead of silently falling back to CPU. Console-mode
(`--console`) services run in the user's own session and spawn the worker as a
normal child process. If no interactive user session exists, the worker starts
in session 0 and GPU jobs fail in pre-flight / `Engine::load` with a clear
"No … GPU device is available in this process session" error (they are not run
on the CPU under a GPU backend label). The service log records
`Inference worker process started in interactive user session 1 (pid …)` and
the worker handshake includes `session 1`.

If the **service process itself** is terminated (e.g. crash), the operating
system closes the worker's stdin pipe. The worker cancels any active
generation, waits for the generation thread to stop and exits, so no orphaned
process keeps the model in memory. SCM restarts the service according to its
failure actions (5 s, 15 s, 60 s; counter reset after 86400 s). On startup the
service marks jobs left in a running state as `interrupted`; the next job
starts a fresh worker. See `docs/TEST_RESULTS.md` §3 (tests 5/5a) for the
verified timings.

## Client auto-start for every user

Machine-wide `HKLM\Software\Microsoft\Windows\CurrentVersion\Run` values are
written by the installer and by `scripts\create-backend-service.ps1`:

| Value name | Command | Purpose |
| --- | --- | --- |
| `WallpaperAIUserAgent` | `"<install dir>\WallpaperAIUserAgent.exe"` | tray icon, wallpaper apply, presence reporting |
| `WallpaperAI` | `"<install dir>\WallpaperAI.exe" --autostart` | GUI started hidden in the background |

`HKLM\...\Run` entries are executed at every interactive logon for **every**
user account on the machine, including accounts created after installation. The
client processes create their per-user folders under `%LocalAppData%\WallpaperAI`
on first use, so no per-user registration or Active Setup step is required. The
script also removes legacy `HKCU\...\Run` entries with the same names so the
clients are not started twice.

The GUI started with `--autostart` (aliases `--minimized`, `--hidden`) does not
show its window; a left click on the tray icon (or launching `WallpaperAI.exe`
again) signals the `Local\WallpaperAI.GuiShow` event and shows it. Only one GUI
instance exists per desktop session (`Local\WallpaperAI.Gui` mutex).

## Per-user agent startup and tray

- The agent runs in the interactive user session, not as a service.
- It identifies the user/session, reports online status, active monitors, idle
  time since last input (`idle_secs`) and desktop lock state (`session_locked`,
  from `WTSSessionInfoEx` `SessionFlags`) to the service through `AgentPoll`.
- It applies wallpapers queued by `ApplyWallpaper` / schedule "Apply as
  wallpaper" using `IDesktopWallpaper` (with `SystemParametersInfoW` fallback),
  including per-monitor targeting and fit position.
- **Tray icon**: drawn at runtime by the agent itself (`icon.rs`, GDI
  `CreateIconIndirect` from a 32×32 RGBA bitmap — a rounded indigo tile with a
  sun and snow-capped peaks). No external `.ico` or resource compiler is
  required; the generic application icon is used only if GDI icon creation fails.
- **Left single click** opens the app window (`Local\WallpaperAI.GuiShow`, or
  launches `WallpaperAI.exe` when the GUI is not running).
- **Right click** opens a context menu with exactly three items:
  - `Generate` — enqueue a job from the current settings (`source = "tray"`,
    quiet if `Always use quiet mode` is set),
  - `Generate quiet` — enqueue with `quiet = true`,
  - `Exit` — signals `Local\WallpaperAI.GuiQuit` and exits the agent loop, so the
    tray icon disappears. The background service and its jobs keep running.
- The agent stores a "last applied" wallpaper path in service state so
  "Restore previous wallpaper" can undo an apply (per-monitor previous paths
  are reported in `AgentAck`).

## Interactive user, presence and multi-user policy

The service tracks which interactive user currently owns background work and
whether the user is present:

- **User resolution** (`AppState::presence` / `sync_owner` in `state.rs`):
  prefers the console session when it has a signed-in user (WTS user name or
  online agent for that session); otherwise the most recently seen online
  agent's session; otherwise the first active user session from the WTS
  enumeration (`select_user_sessions`, e.g. the active RDP session when the
  console sits at the logon screen without a user).
- **Presence**: lock state and idle seconds come from the online agent for the
  current session; if the agent is not running, the service uses
  `WTSSessionInfoEx` lock state and its own idle timer (only meaningful when
  running interactively in that session).
- **User active** → background jobs (quiet, schedules, idle, tray) run with
  quiet limits: `quiet_threads` cores (the lowest selected cores from
  `cpu_cores`), below-normal priority, VAE tiling, GPU cap `quiet_gpu_limit_mb`
  passed as `max_vram`, working-memory budget check.
- **User away** (no input for `away_minutes`) **or desktop locked while a user
  is signed in** → background jobs are *boosted to full power*: full threads
  (`cpu_threads` or all logical CPUs), all selected cores, normal priority, no
  quiet tiling (GPU outputs above 1 megapixel still enable VAE tiling in the
  engine). Resource checks still apply: available RAM, a matching GPU device in
  the worker session, free VRAM of the selected GPU at least the 256 MB reserve
  (GPU backends only; fitting is left to the engine's `auto_fit`), battery
  policy. Manual (non-background) jobs always run at full power.
- **CPU core selection**: `Settings.cpu_cores` (`""` = all, or `0,2-5`) is
  parsed into a 64-bit affinity mask (`parse_core_mask`). The runner sends
  `affinity_mask` to the worker, which calls `SetProcessAffinityMask` for the
  duration of the job and restores the previous mask afterwards; thread counts
  are clamped to the number of selected cores.
- **Sign-out / user switch**: when a different interactive user appears or the
  last user signs out, `sync_owner` cancels the previous user's queued
  background jobs (marked `Cancelled` in the database), sends `Cancel` for an
  active background job, clears queued wallpaper actions and pending applies,
  and drops delivery of actions to agents of other sessions. The scheduler only
  enqueues while a current interactive user exists and serves the new user
  after a switch. Manual jobs from the old user are not cancelled, but their
  wallpaper is not applied to another user's desktop (`can_apply_for_job`).
- **Background triggers**: the background loop evaluates pre-run conditions
  before enqueueing anything. Idle generation fires when enabled, a user is
  signed in, not paused, worker idle, battery policy allows it, `idle_secs >=
  idle_minutes*60`, CPU ≤ `idle_cpu_below` and free RAM ≥
  `idle_min_free_ram_mb` (checked for 30 s before enqueueing, 30-minute
  spacing; `source = "idle"`). Lock generation (`lock_generation_enabled`)
  fires on an unlocked→locked transition in the presence snapshot, after the
  same checks except idle time, retries while locked, and has a 5-minute
  cooldown (`source = "lock"`). Both triggers enqueue quiet jobs using the
  fixed global `settings.prompt` / `settings.negative_prompt` (with the
  built-in default landscape prompt only when `settings.prompt` is blank);
  they never use a schedule's random prompt list. Schedules additionally
  evaluate their own
  `require_idle` / `min_idle_minutes` / `require_locked` / `max_cpu_percent` /
  `min_free_ram_mb` conditions (see `docs/ARCHITECTURE.md` and
  `docs/IPC_PROTOCOL.md`).
- `ServiceStatus` exposes `active_user`, `active_session`, `session_locked`,
  `full_power_background` and `presence_detail`; the GUI Status page shows the
  interactive user and the current power policy in its status text.

## Directories and permissions

| Path | Contents | Created by |
| --- | --- | --- |
| `<install dir>` | binaries, `engines\<backend>\`, docs | installer |
| `%ProgramData%\WallpaperAI\settings.json` | settings | service/GUI (first use) |
| `%ProgramData%\WallpaperAI\wallpaper.db` | SQLite: jobs, history, schedules, models, LoRA adapters | service |
| `%ProgramData%\WallpaperAI\models` | imported and auto-discovered model files | installer / service |
| `%ProgramData%\WallpaperAI\loras` | imported and auto-discovered LoRA adapter files | installer / service |
| `%ProgramData%\WallpaperAI\logs` | service log | installer / service |
| `%ProgramData%\WallpaperAI\tmp` | temporary files | installer |
| `C:\Users\<user>\Pictures\Wallpaper AI` | generated PNG wallpapers (the only per-user folder) | installer / service |

The installer creates these directories, grants the local `Users` group modify
rights on `%ProgramData%\WallpaperAI` recursively, and creates
`Pictures\Wallpaper AI` for the installing user. All shared data (settings,
database, models, LoRAs, schedules, logs, tmp) lives in `%ProgramData%\WallpaperAI`,
so the service, agent and GUI see the same data regardless of session or user.
Only generated images are written to the user's Pictures folder.

On first start after upgrading from a version that kept data in
`%LocalAppData%\WallpaperAI`, the service moves existing files into
`%ProgramData%\WallpaperAI` (legacy images go to `Pictures\Wallpaper AI`) and
rewrites stored paths in the database and settings. `WALLPAPER_AI_DATA_DIR`
overrides the shared data root and is intended for isolated tests only (images
then go to `<override>\images`).

## Logs and diagnostics

Every backend `tracing` record is written to three sinks (see
`crates\wallpaper-service\src\logfile.rs`):

| Sink | Where | Levels | Notes |
| --- | --- | --- | --- |
| Rotating file | `%ProgramData%\WallpaperAI\logs\service.log` (SCM and `--console`) / `WALLPAPER_AI_LOG_FILE` | all enabled by `RUST_LOG` (default `info`) | rotated at 5 MB, previous file `service.log.1`; also shown in GUI Status & Logs via `GetLogs` |
| Console (stdout) | attached terminal in `--console` | all enabled | no reader when running as an SCM service |
| Windows Event Log | Application log, source `WallpaperAIService` | `INFO`, `WARN`, `ERROR` | Event ID 1001 Information, 1002 Warning, 1003 Error; message is the formatted log line; one event per record |

The Event Log sink is optional: if the source registry key is missing or
`ReportEventW` fails, the service disables that sink for the process and writes
one "Event Log sink disabled" note to the file/console log; logging itself is
never blocked and does not recurse. Event messages are capped at 30 000
characters (the Event Log per-string limit is 32 766).

Other diagnostics:

- Worker stderr is captured line-by-line into the service log with a
  `[worker]` prefix.
- `Get-WinEvent -FilterHashtable @{LogName='Application'; ProviderName='WallpaperAIService'}`
  (or Event Viewer → Windows Logs → Application) shows the service events.
- `sc.exe query WallpaperAIService`, `sc.exe qc WallpaperAIService` and
  `Get-WinEvent -LogName System` (Service Control Manager events 7036/7031/7034)
  show SCM state and recovery restarts.
- `wai-cli status`, `wai-cli logs --lines 200`, `wai-cli metrics`,
  `wai-cli raw build\req_app_metrics.json` (`{"cmd":"GET_APP_METRICS"}`) for the
  backend-only monitor values.
- Per-job policy line in the service log, e.g.
  `Job <id> policy: mode=quiet (User active ...) threads=1 cores=0x1 ...` or
  `mode=full (boosted: Desktop locked ...) threads=10 cores=0x3ff ...`, shows
  the effective power mode, affinity mask, VRAM cap, RAM check and priority.

## Uninstall

The Inno Setup uninstaller, `scripts\uninstall-app.ps1` (program folder +
`uninstall-service.ps1`) or `scripts\uninstall-service.ps1` directly:

1. stops the service and waits for it to stop,
2. deletes the service registration (retrying while it is marked for deletion),
3. removes the Application Event Log source key `WallpaperAIService`,
4. removes the `WallpaperAIUserAgent` and `WallpaperAI` Run values,
5. terminates running `WallpaperAIUserAgent.exe` and `WallpaperAI.exe`
   processes,
6. removes installed binaries and (for `uninstall-app.ps1` / installer) the
   install directory and shortcuts; user data and the data directories are kept
   (delete `%LocalAppData%\WallpaperAI` and `%ProgramData%\WallpaperAI`
   manually if a clean wipe is wanted).
