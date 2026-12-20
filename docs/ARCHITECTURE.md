# Architecture

Wallpaper AI is split into a background Windows service that owns all work, a
`LocalSystem`-hosted inference worker process, a per-user desktop agent that
applies wallpapers in the interactive session, and a Slint GUI that is only a
client. Closing the GUI never stops a running job.

```text
+------------------+   named pipe    +-----------------------------+
|  WallpaperAI.exe |<--\\.\pipe\--->| WallpaperAIService.exe      |
|  (Slint GUI)     |  WallpaperAI   |  - job queue / runner       |
+------------------+                |  - scheduler loop           |
                                    |  - SQLite history/schedules |
+------------------+   same pipe    |  - settings, logs, status   |
| UserAgent.exe    |<-------------->|  - worker supervisor        |
| (desktop agent)  |                +--------------+--------------+
| tray + wallpaper |                               | stdin/stdout JSON
+------------------+                               v
                                    +-----------------------------+
                                    | WallpaperAIInferenceWorker  |
                                    |  - loads stable-diffusion.  |
                                    |    dll from engines\<b>\    |
                                    |  - generation, cancel, probe|
                                    +-----------------------------+
```

## Workspace layout

| Crate | Binary | Responsibility |
| --- | --- | --- |
| `wallpaper-core` | library | Shared types (`Job`, `GenerationParams`, `Schedule`, `Settings`, `ModelRecord`, `HistoryRecord`, ...), path resolution, settings persistence, SQLite database, system metrics. |
| `wallpaper-ipc` | library + `examples/wai-cli.rs` | Length-prefixed JSON protocol types, named-pipe server/client transport with pipe ACL, diagnostic CLI. |
| `wallpaper-inference` | `WallpaperAIInferenceWorker.exe` | `stable-diffusion.dll` FFI (`libloading`), engine abstraction, worker event loop, device/model probes, Windows process priority handling for quiet mode. |
| `wallpaper-scheduler` | library | Next-run computation for all schedule modes (once, daily, weekly, seasonal, random, interval), seasonal prompts, random category prompts. |
| `wallpaper-service` | `WallpaperAIService.exe` | SCM service + `--console` mode, IPC server dispatch, job runner/queue, worker supervisor, scheduler loop, idle-generation loop, rotating logs, agent action queue. |
| `wallpaper-agent` | `WallpaperAIUserAgent.exe` | Per-user interactive-session process: wallpaper application (`SystemParametersInfoW`), tray icon/menu, autostart via Run key, forwards tray actions to GUI/service. |
| `wallpaper-gui` | `WallpaperAI.exe` | Slint UI; all data comes from the service over IPC. Single-instance mutex and activation events. |

The C++ engine lives under `inference/stable-diffusion.cpp` and is compiled to
`engines/<backend>/` (`stable-diffusion.dll`, `vocab_data/`, plus `sd-cli.exe`
and `sd-server.exe` for diagnostics). No Python runtime, Electron, OpenGL
inference, or cloud API is part of the product.

## Service process (`WallpaperAIService.exe`)

- Runs as a real Windows service (`ServiceEntry` in `service.rs`) under
  `LocalSystem`, or foreground with `--console` for development.
- `main.rs` starts a Tokio multi-thread runtime with three worker threads
  (intentionally small for low-RAM machines).
- **State** (`state.rs`): settings, model library, monitor list, device list,
  job queue, active worker metadata, per-session agent polls (user, idle time,
  lock state), interactive owner session, wallpaper state, log ring.
  `presence()` derives the active user and whether background jobs should be
  boosted to full power (desktop locked with a signed-in user, or idle for
  `away_minutes`); `sync_owner()` detects sign-out and user switches, cancels
  the previous user's queued/active background jobs, drops pending wallpaper
  actions and restricts action delivery to the owner's agent.
- **IPC server** (`server.rs`): accepts local connections on
  `\\.\pipe\WallpaperAI`, decodes length-prefixed JSON requests, dispatches to
  handlers and returns one response.
- **Runner** (`runner.rs`): single active generation at a time (FIFO queue with
  priorities); spawns `WallpaperAIInferenceWorker.exe`, tracks job progress,
  cancellation, retries, interruption on service shutdown, and output files.
  After writing a completed job's history record it calls
  `AppState::enforce_history_limit()`; `update_settings` and startup also
  enforce the configured limit.
  When the service runs in session 0 (SCM/LocalSystem) and a user is signed in
  to an active interactive user session (WTS session enumeration prefers an
  active RDP/console user session over an empty console session), the worker
  and short-lived device probes are launched in that interactive session
  (`winsession.rs`: `WTSQueryUserToken` + `DuplicateTokenEx` +
  `CreateEnvironmentBlock` + `CreateProcessAsUserW` with inherited pipe
  handles); console-mode services and the fallback path spawn a normal child
  process. This is required on the test Hyper-V GPU-PV VM, where Vulkan
  exposes the GPU only inside the interactive session. Before a GPU job the
  pre-flight check only considers devices whose `backend` matches the selected
  GPU backend; if no such device is visible it fails the job with a clear
  message instead of running on the CPU and labelling it as GPU. Free-VRAM
  handling is described under "Resource policy" below: the engine's `auto_fit`
  and VAE tiling decide whether a job fits, while the pre-flight only refuses a
  device with less than the 256 MB reserve free.
- **Worker supervisor**: detects worker exit, reports `restarts`, restarts on
  demand (`RestartWorker`), before the next job, and immediately (1500 ms
  backoff) after an unexpected exit during a job, in the user session; a 5 s
  ticker restarts it if the user session it ran in disappears; a dead worker
  never stops the service.
- **Scheduler loop** (`loops.rs`): wakes periodically, syncs the interactive
  owner, checks enabled schedules and battery state, enqueues due jobs only
  while a current interactive user exists, computes next run; supports
  pause/resume. After a user switch the scheduler serves only the new user.
- **Idle loop**: optional automatic generation when CPU usage, free RAM and
  the interactive user's idle time thresholds are met (boolean `has_user`
  required; in session 0 the local idle timer is not used).
- **Logging** (`logfile.rs`): every `tracing` record is formatted once
  (UTC timestamp, level, target, message) and teed to three best-effort sinks
  by a custom `MakeWriter`: the size-rotating log file (5 MB, `.log.1`
  backup; `%ProgramData%\WallpaperAI\logs\service.log` for the SCM service,
  `%LocalAppData%\WallpaperAI\logs\service.log` or `WALLPAPER_AI_LOG_FILE` for
  `--console`), stdout (visible in `--console`), and the Windows Application
  event log under source `WallpaperAIService` via `RegisterEventSourceW` /
  `ReportEventW` (`INFO`→Event ID 1001 information, `WARN`→1002 warning,
  `ERROR`→1003 error; `DEBUG`/`TRACE` stay in file/console). A missing event
  source or a failed `ReportEventW` disables only the Event Log sink and leaves
  a one-time note in the file/console log; it never recurses into logging or
  blocks the service.
- **Backend monitor** (`appmetrics.rs`, `GetAppMetrics`): samples only the
  service process and the current inference worker PID (not the whole PC):
  CPU from `GetProcessTimes` deltas normalised by all logical CPUs, RAM from
  `K32GetProcessMemoryInfo` (working set and private bytes), disk I/O from
  `GetProcessIoCounters` transfer deltas, on-disk size of `app_home` +
  `user_data` (recursive, cached ~10 s), and GPU utilization for the same PIDs
  from the PDH `\GPU Engine(*)\Utilization Percentage` English counter
  (`PdhAddEnglishCounterW`). PDH values are filtered by the `pid_<n>_` prefix
  of the instance name and clamped to 0–100; an unavailable counter yields
  `gpu_percent = null` and a diagnostic `gpu_note` instead of failing the
  request. When the selected backend is a GPU engine, the worker is running
  and PDH yields 0.0% (Windows on the GPU-PV test VM creates GPU Engine
  instances only for D3D processes, not the Vulkan worker), the sampler falls
  back to NVIDIA NVML (`nvml.dll`, loaded with `libloading`) and reports
  device-wide utilization with a matching `gpu_note`. The sampler lives behind
  a `Mutex` in `AppState`.
- **Agent queue**: actions for the desktop agent (`ApplyWallpaper`,
  `RestoreWallpaper`, completion `Notify`) are queued in state and fetched by
  `AgentPoll`; the agent reports online status, wallpaper result and
  scheduler-pause state. Each `AgentPoll` response also carries
  `notification_job`, computed by `AppState::notification_job()`: when
  `notifications_enabled` is true it selects the active background job or else
  the first queued background job (`is_background()`: quiet / schedule / idle /
  lock / tray), never a manual foreground GUI job. Completion notifications in
  `runner::complete_job` are gated by the same background predicate, while the
  agent's native toast module (`toast.rs`, `NativeToasts`) mirrors that job
  into a real Windows 11 Shell notification (`ToastNotificationManager`,
  ToastGeneric XML with title/prompt and a `<progress>` bar plus status bound to
  `NotificationData`): it is updated with `UpdateWithTagAndGroup`, removed via
  `History().RemoveGroupedTagWithId` when the job stops or notifications are
  off, honours `ToastNotifier::Setting()`, and stops updating after
  `NotificationNotFound` (user dismissed or clicked an action). Cancel/body
  activations are protocol URIs (`wallpaperai:cancel/<job_id>`,
  `wallpaperai:open`) registered under HKCU/HKLM Classes; the Shell launches
  `WallpaperAIUserAgent.exe --toast-action <uri>` which sends
  `CancelGeneration { job_id }` or opens the GUI. Unpackaged toast delivery
  requires the `WallpaperAI.Desktop` AUMID registration and a Start Menu
  shortcut carrying `System.AppUserModel.ID`; the installer/`install-app.ps1`
  stamp the shortcut, `--register-toast` writes the keys, and the agent
  self-heals both at startup (per-user fallback shortcut only if the common
  shortcut is missing or lacks the AUMID).

### Data directory resolution

- Per-user data: `%LocalAppData%\WallpaperAI\` (`settings.json`, `wallpaper.db`,
  `images/`, `models/`, `logs/`, `tmp/`). Override for tests:
  `WALLPAPER_AI_DATA_DIR`.
- A service running in session 0 resolves the active interactive user
  session's profile via `WTSQueryUserToken` + `GetUserProfileDirectoryW`
  (iterating the WTS-enumerated active user sessions, so an RDP-only logon
  uses the RDP user's profile instead of the empty console), so it uses the
  interactive user's data instead of the SYSTEM profile. If no user is logged
  in it falls back to `%ProgramData%\WallpaperAI\userdata`.
- Machine-wide: `%ProgramData%\WallpaperAI\logs\service.log`.
- Installation root: directory of the executable; override with
  `WALLPAPER_AI_HOME`. `engines/<backend>/` is resolved under that root.

## Inference worker (`WallpaperAIInferenceWorker.exe`)

- Default mode `--stdio`: newline-delimited JSON requests on stdin, events on
  stdout. Requests: `Generate`, `Cancel`, `ProbeModel`, `Ping`, `Shutdown`.
  Events: `Ready`, `Loading`, `Progress`, `Done`, `Error`, `ProbeResult`,
  `Pong`, `Bye`.
- Diagnostics: `--version`, `--probe <model> --engine-dir <dir>`,
  `--probe-devices --engine-dir <dir> [--backend <key>]`.
- Engine directory selection: `engines/<backend-key>`; `auto` prefers an
  installed GPU engine (`cuda`, then `vulkan`) over `cpu`, but only uses CUDA
  when the installed CUDA engine's `--probe-devices` reports a device with
  `backend == "cuda"` in the active user session (the service runs the probe
  cross-session from session 0 and caches the result, including negative
  results, for 30 s in `AppState.cuda_probe_cache`). An explicit `cuda` request
  also falls back to the next installed engine (`vulkan`, then `cpu`) when
  `engines\cuda` is absent or exposes no usable CUDA device: the service logs a
  warning (`CUDA inference engine is not installed…` or `CUDA inference engine
  is installed but exposes no usable CUDA device in the active session; using
  the '<k>' engine instead (the job history records the actual backend)`), the
  worker runs the fallback engine, and job history plus the GUI completion
  toast show the backend that actually ran (`vulkan`), never the requested
  label. `vulkan` and `cpu` stay strict (missing engine → clear "engine not
  installed" error). On GPU backends `Engine::load` enumerates the devices of
  the loaded engine DLL and refuses to create a context when no device of the
  requested backend (e.g. `Vulkan0` for `vulkan`) is exposed in the worker's
  session, so a GPU-labelled job cannot silently fall back to CPU inference.
  The engine DLL itself is loaded with
  `LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS`
  (`crates/wallpaper-inference/src/ffi.rs`), so dependencies sitting next to
  it — `cudart64_12.dll`, `cublas64_12.dll`, `cublasLt64_12.dll` in
  `engines\cuda` — are resolved from the engine directory without the CUDA
  Toolkit being on `PATH`. A relative engine path is converted to an absolute
  path before loading (`LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR` requires one).
- The worker keeps the loaded engine context when consecutive jobs use the same
  engine directory, model path, thread count, quiet flag, device, VAE path and
  quiet VRAM cap; this avoids paying the model load cost twice for
  retries/regenerations. Any change releases the old engine first so its memory
  is returned.
- Cancellation: a generation thread runs the blocking engine call; the main
  thread keeps reading stdin, sets the cancel flag and invokes the engine cancel
  callback, then returns an `Error` with `cancelled: true`.
- Service disconnect: when stdin reaches EOF (the service process died), the
  worker sends itself `Cancel` for any active job, waits for the generation
  thread to stop, drops the worker/event sender so the stdout writer can finish
  and exits. This prevents an orphaned worker from staying alive with the loaded
  model after a service crash (see `docs/TEST_RESULTS.md` test 5a).
- Resource policy (`runner.rs`): before spawning the engine the service always
  checks free host RAM (working-memory estimate + 256 MB reserve), that the
  selected GPU backend exposes a device in the worker's session, that its free
  VRAM is at least the 256 MB reserve (`sd_device_memory` via `probe_devices`),
  and the battery policy for background jobs. The pixel-based VRAM estimate
  (weights + buffers + 256 MB) is only logged for information: it counted the
  model weights twice once the worker kept them resident (it predicted ~9025 MB
  for 1920×1080 on an 8 GB card reporting ~4072 MB free), so fitting is left to
  the engine's `auto_fit` and VAE tiling, which are authoritative. Quiet jobs
  are restricted to the lowest `quiet_threads` of `cpu_cores` (sent as
  `affinity_mask`), run at `BELOW_NORMAL_PRIORITY_CLASS`, enable VAE tiling and
  `auto_fit`, and pass `quiet_gpu_limit_mb` as `max_vram` on GPU backends; the
  service also rejects quiet jobs whose estimated working memory exceeds the
  quiet memory budget. Independently of quiet mode, GPU jobs above 1 megapixel
  (for example 1920×1080) enable VAE tiling up front (`should_tile_vae` in
  `engine.rs`): a full-frame decode on the 8 GB Vulkan card fails its ~4.8 GB
  allocation and the engine retries with spatial tiling anyway. When the
  presence policy says the user is away or the desktop is locked (with the
  user still signed in), background jobs are boosted: full threads, all selected
  cores, normal priority, no quiet tiling (large GPU outputs still tile) — every
  resource check still applies. To apply the full-power boost the quiet flag
  sent to the worker is cleared, and `affinity_mask` selects all allowed cores.

## Desktop agent (`WallpaperAIUserAgent.exe`)

- Starts at user logon for every user (HKLM `Run` value `WallpaperAIUserAgent`).
- Polls the service (`AgentPoll`) with the user name, session id, monitors,
  idle seconds and desktop lock state, and applies queued wallpaper actions in
  the interactive session, with the user's own token and desktop. The service
  never tries to set a wallpaper from session 0.
- Applies via `SystemParametersInfoW(SPI_SETDESKWALLPAPER, ..., SPIF_UPDATEINIFILE | SPIF_SENDWININICHANGE)`
  after copying/validating the source image; fit modes (`fill`, `fit`,
  `stretch`, `center`, `tile`, `span`) are mapped to wallpaper style registry
  values and written with `IDesktopWallpaper`-compatible behavior where
  available; the display name/id is resolved from the monitor list.
- Creates its own notification-area icon at runtime (`icon.rs`: GDI
  `CreateIconIndirect` from a rendered 32×32 RGBA tile, no `.ico` asset).
  Left single click opens the GUI (`Local\WallpaperAI.GuiShow`, or launches
  `WallpaperAI.exe` when it is not running). Right click opens a context menu
  with exactly `Generate`, `Generate quiet`, `Exit`: the first two enqueue a
  `source = "tray"` job (quiet forced for `Generate quiet`), `Exit` signals
  `Local\WallpaperAI.GuiQuit` and stops the agent loop, removing the tray icon.
  Only one GUI instance exists per session (`Local\WallpaperAI.Gui` mutex).
- **Quiet/background generation toast** (`toast.rs`): while a quiet or
  background job is active or queued (and `notifications_enabled` is true), the
  agent synchronises a real Windows 11 system toast hosted by Windows Shell:
  title (`Quiet generation`/`Background generation`), prompt, live
  stage/step/elapsed status and a native `<progress>` bar (determinate while
  sampling steps are reported, indeterminate for queued/loading/starting/
  cancelling) plus a native `Cancel` action. The toast XML is posted through
  `ToastNotificationManager::CreateToastNotifierWithId` under AUMID
  `WallpaperAI.Desktop` and data-bound values are refreshed with
  `ToastNotifier::UpdateWithTagAndGroup` (tag `wai-progress`, group
  `wallpaperai`, throttled, monotonic sequence numbers). Clicking Cancel
  activates `wallpaperai:cancel/<job_id>`; clicking the toast body activates
  `wallpaperai:open`; the registered protocol command runs
  `WallpaperAIUserAgent.exe --toast-action <uri>`, which validates the URI and
  sends `CancelGeneration { job_id }` or opens the GUI. The toast is removed
  when the job finishes, fails, is cancelled, notifications are turned off, the
  system toast setting is not `Enabled`, the service is lost or the agent
  exits. Manual foreground generation in the open GUI window does not show a
  toast. The tray's Generate actions do not show an immediate "started" balloon
  any more; completion notifications for background/quiet jobs remain ordinary
  tray balloons from the service.
- **Toast identity registration** (`--register-toast [<shortcut.lnk>]` and
  agent startup): writes `HKCU\Software\Classes\AppUserModelId\WallpaperAI.Desktop`
  (`DisplayName`, `IconUri`, `ShowInSettings`) and
  `HKCU\Software\Classes\wallpaperai` (`URL Protocol`, default description,
  `shell\open\command` = `"<agent>" --toast-action "%1"`), then ensures a Start
  Menu shortcut has `System.AppUserModel.ID` via `IShellLinkW` +
  `IPropertyStore` + `IPersistFile`. It reuses the common shortcut stamped by
  the installer / `scripts\install-app.ps1` if it already carries the AUMID,
  otherwise creates a per-user fallback shortcut. The Inno Setup script also
  registers the AUMID/protocol under HKLM and adds `AppUserModelID` to the
  Start Menu shortcut.
- Agent heartbeat expires after a few seconds so Status can report `online=false`
  if the agent is not running.

## GUI (`WallpaperAI.exe`)

- Slint 1.19 (software/renderer-independent; no OpenGL inference), main thread
  runs the UI; two-thread Tokio runtime runs IPC calls and periodic refresh
  (1.2 s) and forwards updates to the UI thread via a channel and `invoke_from_event_loop`.
- Pure client: generation, scheduling, applying, history, models and settings
  all go through `\\.\pipe\WallpaperAI`. It does not spawn inference. Closing
  the window hides to the tray/background if `close_to_tray` is enabled; the
  service keeps working either way.
- **Offline tolerance**: if the service is stopped, missing or unreachable the
  window still opens and stays interactive. `handle_offline` sets
  `service-available = false`, shows the red-X "Service unavailable" card
  (`danger-soft` background, `Icon` drawn with Slint path commands) with the
  reason, sets the bottom strip to "backend offline — CPU/RAM/disk/GPU metrics
  unavailable", and the backend loop keeps retrying; the first successful
  status response sets `service-available = true`, removes the banner and
  refreshes the strip without restarting the GUI.
- **Backend monitor strip**: an always-visible, always-expanded panel at the
  bottom of every page (no collapse/hide toggle; "Backend monitor" header plus
  the metrics line, which wraps on narrow windows) shows
  `format_app_metrics()` of `GetAppMetrics` — service/worker PIDs, CPU %, RAM
  working set and private MB, on-disk GB/MB, read/write KB/s and GPU % with the
  effective backend (e.g. `[vulkan]`/`[cpu]`) — refreshed every 1.2 s tick.
  Offline, the same panel stays visible and reports the `backend offline` line.
- **Window and chrome**: resizable Slint window with initial client size
  1120×664 and minimum 1000×600; responsive layout; `PButton` widths follow
  caption text; app icon embedded as a Win32 resource in all executables and
  used as the window/taskbar icon (`assets\wallpaperai.ico` / `-256.png`).
- Single instance via named mutex `Local\WallpaperAI.Gui`; activation events
  `Local\WallpaperAI.GuiShow` / `Local\WallpaperAI.GuiQuit`.
- Auto-start mode: `WallpaperAI.exe --autostart` (aliases `--minimized`,
  `--hidden`) runs the event loop without showing the window; the tray's show
  event (or a second launch) shows it. The HKLM Run entry is written for every
  user by the installer and `scripts\create-backend-service.ps1`.
- Settings include `cpu_cores` (CPU core selection, e.g. `0,2-5`),
  `quiet_gpu_limit_mb` (quiet GPU cap) and `away_minutes` (presence boost
  threshold). The Status page text shows the interactive user, lock state and
  current background power policy from `ServiceStatus`.
- Pages: Generate, Schedules, History, Settings, Status & Logs, Weather
  (explicit placeholder), first-run welcome when no model is configured.
  History rows show `Apply`, `Show`, `Save image` and red danger `Delete`;
  Schedules `Delete` uses the same red danger style. Settings adds the
  `Language` selector (`Auto`/`English`/`Русский`) and `History image limit`
  field (`0 = unlimited`).
- **Schedules page and dialog**: the page itself contains only the scheduler
  header (status and `Pause`/`Resume`), a primary `New schedule` button and a
  full-width scrollable list of schedule cards (name, mode badge, `Disabled`
  badge when disabled, summary/next run, `Edit`/`Run`/red `Delete`); with no
  schedules a centered empty-state card shows an icon, explanation and a
  primary `New schedule` button. Create/edit use one in-window modal overlay
  (centered panel, max width 760 px, 24 px margins, height-capped body with
  scrolling while header/footer stay visible); the main UI is disabled and
  backdrop clicks are blocked while it is open. `X`/`Cancel` close without
  calling the service; validation and IPC errors are shown inline above the
  footer (dialog stays open); a successful save closes the dialog, refreshes
  the list and shows a toast. Fields are grouped as Time & mode (name,
  six-mode switch, mode-specific fields; time for Once/Daily/Weekly, date for
  Once, weekdays for Weekly, time + season for Seasonal, interval for
  Interval/Random), Prompt (multiline prompt and negative prompt textareas),
  Image parameters (width, height, steps + hint that empty uses Settings),
  Model & backend (backend `Global`/`Auto`/`CPU`/`Vulkan`/`CUDA`,
  full-width wrapping selectable model rows incl. Default, default-LoRA
  checkbox or selectable adapter rows with weights) and Launch conditions
  (enabled, quiet mode, apply as wallpaper, require desktop locked, require
  idle with idle minutes shown only when enabled, max CPU %, min free RAM MB).
  Existing schedule form state/callbacks and all scheduler/service/IPC/storage
  semantics are reused unchanged; new strings are localized (RU/EN).
- Windows 11 Fluent-style appearance with light and dark palettes switched at
  runtime through the Slint `AppColors` global (`in-out` properties set from
  Rust). `Settings.theme` is `system` (default), `light` or `dark`. `system`
  follows `HKCU\...\Themes\Personalize\AppsUseLightTheme` and the user accent
  color from `HKCU\...\DWM\AccentColor`, re-read on every GUI refresh tick
  (1.2 s), so toggling Windows dark mode updates the window without a restart.
- The Generate page is intentionally minimal: large preview card with in-card
  progress/Cancel only while a job is active, one compact action row, and a
  prompt card (multiline prompt textarea that auto-grows smoothly from 56 to
  120 px and then scrolls internally with cursor-follow and wheel, a
  fixed-height negative prompt textarea, one-line quick settings, Generate).
  Backend, sampler, quiet mode and model/device links are collapsed behind
  "Advanced"; the job queue lives on Status & Logs. Generation logic and the
  backend are unchanged.
- **Localization**: UI literals in `appwindow.slint` are wrapped in `@tr(...)`
  and compiled with bundled gettext catalogues by `slint-build`
  (`with_bundled_translations("translations")`). The Russian catalogue
  (`translations/ru/LC_MESSAGES/wallpaper-gui.po`, 229 entries under
  `msgctxt "AppWindow"`) is built into the GUI binary. At startup, on settings
  load and after settings save, the GUI resolves `Settings.language` (`auto`,
  `en`, `ru`): `auto` calls `GetUserDefaultUILanguage` and maps primary
  language id `0x19` (Russian) to `ru`, all other display languages to `en`.
  `slint::select_bundled_translation("en"|"ru")` switches Slint strings and the
  UI re-renders; Rust-authored dynamic strings (toasts, statuses, validation
  errors, dialog captions) go through `i18n.rs` (`Lang`, `tr`, `tr_fmt` with
  named `{placeholder}` substitution) and fall back to English for unknown
  text.
- **Save image / delete styling**: the Preview card and every History row have
  a `Save image` button that opens a native save dialog (`rfd::FileDialog`,
  localized title and filters), creates the destination folder and copies the
  source PNG bytes with `std::fs::copy` (appending `.png` only when the chosen
  filename has no extension); cancelling does nothing. `PButton` has a `danger`
  (red) style used by History and Schedules `Delete` buttons.
- **History retention**: `Settings.history_limit` (default 100, `0` =
  unlimited, sanitized to `0..=100000`) caps retained history.
  `Db::prune_history(keep)` removes rows beyond the newest `keep` ordered by
  `created_at DESC, rowid DESC` and returns them;
  `AppState::enforce_history_limit()` deletes their files only when the stored
  path is under `images_dir()` and logs the count. It runs at service startup,
  in `update_settings`, and after `runner::complete_job` writes a history
  record. Saving/reloading settings makes the GUI refresh History and clear the
  preview if its image file was removed.
- Preview images and history thumbnails are decoded to raw RGBA on a worker and
  converted to Slint images on the UI thread; only validated local file paths
  cross the pipe. Image preview panes never load remote resources.

## Scheduler

- `wallpaper-scheduler` computes `next_run` in local time from the stored
  `Schedule` fields (`mode`, time, date, weekday mask, interval, season,
  category/custom prompt, quiet, apply, enabled).
- Modes: `once` (specific date and time), `daily`, `weekly`, `seasonal`
  (auto season from calendar/hemisphere or forced season), `random`
  (interval + optional category/custom prompt, uses random built-in prompts),
  `interval` (every N minutes). Random/interval jobs default to quiet mode.
- `RunScheduleNow` enqueues immediately without changing the next scheduled
  run. `PauseScheduling` stops automatic enqueueing while manual generation and
  manual run-now still work.
- Per-schedule overrides: `params.backend` (`None` = global setting,
  `"auto"` = CUDA → Vulkan → CPU among installed engines, skipping CUDA when
  its probe exposes no CUDA device, or an explicit `cpu`/`vulkan`/`cuda`;
  explicit `cuda` falls back to installed Vulkan/CPU when no CUDA engine is
  present or the installed CUDA engine exposes no usable CUDA device, and
  history records the actual backend),
  `params.model_id` (falls back to the global default
  model), `params.loras` (`None` = `settings.default_loras`, `Some(list)` = the
  schedule's own adapters/weights). Desktop fit and upscaling follow the global
  `auto_fit_desktop` / `upscale_to_desktop` settings for every job source.
- Pre-run conditions: `wallpaper_scheduler::evaluate_conditions` is a pure
  function over `RunConditions` (require idle + minutes, require locked, max
  CPU %, min free RAM MB) and `ConditionInput` (user signed in, paused, busy,
  locked, idle seconds, battery, CPU %, free RAM). The scheduler loop calls it
  before every automatic enqueue. A failed condition defers the run (retry
  every 30 s, logged); after the 15-minute grace window the occurrence is
  skipped, `last_run_at` updated and the next run computed (once-schedules are
  disabled); `require_locked` schedules wait for the lock while a user is
  signed in. Battery policy postpones by 10 minutes as before.
- Background triggers (idle and lock) live in `loops.rs` and go through the
  same evaluator before `enqueue_job`. The lock trigger fires on a real
  unlocked→locked transition (`presence.has_user && presence.locked`) when
  `settings.lock_generation_enabled` is on, checks paused/busy/battery/CPU/RAM,
  retries while locked, and has a 5-minute cooldown; `source = "lock"` jobs
  are background jobs (boosted to full power while locked and cancelled on a
  user switch). Idle generation (`source = "idle"`) keeps its existing 30-min
  spacing and full-power boost while away.
- Desktop fit target: `AppState::desktop_target_size()` uses the primary
  monitor reported by the agent, else `GetSystemMetrics(SM_CXSCREEN/SM_CYSCREEN)`
  of the service process; `enqueue_job` fills `target_width/height` when
  `fit_to_desktop` is set and the caller did not pass explicit target
  dimensions. The worker applies `plan_fit`/`fit_to_desktop` to the decoded
  image and reports the final dimensions in `Done`.

## Persistence

- SQLite (`wallpaper.db`) via bundled `rusqlite`: jobs, history, schedules,
  model records, and LoRA adapter records (`loras` table: id, name, file_name,
  path, size_bytes, status `unverified`/`ready`, message, added_at). Adapter
  files live in `%LocalAppData%\WallpaperAI\loras`; files dropped there
  manually are picked up by the startup scan. `ImportModel` and `ImportLora`
  take `copy_to_library` (default `true`): when `false` (or when the file is
  already inside the library folder) the service registers the canonical source
  path and uses it in place without copying; model records are deduplicated by
  canonical path as well as path string. Settings are in `settings.json`;
  compatibility is handled by `#[serde(default)]` fields (including new
  `default_loras`, `auto_fit_desktop`, `upscale_to_desktop`,
  `lock_generation_enabled`, `copy_imports_to_library` defaulting to `true`,
  `language` defaulting to `auto`, and `history_limit` defaulting to `100`).
- History records store prompt, negative prompt, parameters, output path,
  status, backend, elapsed time and timestamps. Deleting history can optionally
  delete the image file; retention pruning also removes old history rows and
  their image files under `images_dir()` (never files outside it). Models are
  never downloaded automatically.

## Security and robustness

- Named pipe is local-only and restricted with a security descriptor for
  `Authenticated Users` (interactive local users), built with Win32 security
  APIs in `transport.rs`. The service does not listen on TCP/UDP.
- All image/model paths are validated as existing local files; wallpaper paths
  are restricted to known image extensions.
- Errors from the engine, worker and IPC are surfaced as job failures, status
  messages, `Response::Error` codes and log entries; they are not silently
  swallowed. Worker crashes are counted and reported in Status.
- Panics in IPC handlers are avoided where practical; the service's Tokio tasks
  log errors and continue accepting connections.
