# Architecture

Wallpaper AI is split into a background Windows service that owns all work, a
`LocalSystem`-hosted inference worker process, a per-user desktop agent that
applies wallpapers in the interactive session, and a Tauri 2 GUI (Microsoft
Edge WebView2 hosting a static HTML/CSS/ES-module frontend) that is only a
client. Closing the GUI never stops a running job.

```text
+------------------+   named pipe    +-----------------------------+
|  WallpaperAI.exe |<--\\.\pipe\--->| WallpaperAIService.exe      |
|  (Tauri 2 GUI)   |  WallpaperAI   |  - job queue / runner       |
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
| `wallpaper-scheduler` | library | Next-run computation for all schedule modes (once, daily, weekly, seasonal, interval, idle), seasonal prompts, per-schedule prompt selection (fixed prompt or random prompt list with entry negative prompts). |
| `wallpaper-service` | `WallpaperAIService.exe` | SCM service + `--console` mode, IPC server dispatch, job runner/queue, worker supervisor, scheduler loop, idle-generation loop, rotating logs, agent action queue. |
| `wallpaper-agent` | `WallpaperAIUserAgent.exe` | Per-user interactive-session process: wallpaper application (`SystemParametersInfoW`), tray icon/menu, autostart via Run key, forwards tray actions to GUI/service. |
| `wallpaper-gui` | `WallpaperAI.exe` | Tauri 2 + WebView2 GUI; static ES-module frontend in `crates/wallpaper-gui/webui` embedded into the binary. All data comes from the service over IPC. Single-instance mutex and activation events. |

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
  `RestoreWallpaper`, completion
  `Notify { title, body, image_path, undo_label, apply_label, apply_job_id }`)
  are queued in state and fetched by `AgentPoll`; the agent reports online
  status, wallpaper results (`ack` + additional `acks` for batched actions) and
  scheduler-pause state. Completion `Notify` text is localized (explicit
  `language` setting, or the Windows UI language for `auto`), carries the
  generated image as a preview, and offers exactly one action: `undo_label`
  (`Отменить применение` / `Undo apply`) when the desktop wallpaper was applied,
  or `apply_label` (`Установить обои` / `Set wallpaper`) together with
  `apply_job_id` when only the lock screen was updated or the image was generated
  without being applied. Clicking the apply action sends
  `ApplyJobWallpaper { job_id }`: `server::apply_job_wallpaper` loads the
  completed job from the database, validates its generated image, queues a
  desktop apply, and (when notifications are enabled) queues a replacement
  `Notify` (`Wallpaper updated` / `Обои обновлены`, same preview, `undo_label`)
  so the completion toast changes into the undo state. Each `AgentPoll` response
  also carries `notification_job`, computed by `AppState::notification_job()`:
  when `notifications_enabled` is true it selects the active background job or
  else the first queued background job (`is_background()`: quiet / schedule /
  idle / lock / tray), never a manual foreground GUI job, plus
  `notification_language` (`"ru"` or `"en"`, resolved from `Settings.language`
  by `runner::notification_language_code`, `auto` following the Windows UI
  language with English fallback) so the live progress toast uses the same
  language. Completion notifications in `runner::complete_job` are gated by the
  same background predicate, while the agent's native toast module (`toast.rs`,
  `NativeToasts`) mirrors that job into a real Windows 11 Shell notification
  (`ToastNotificationManager`, ToastGeneric XML with the application icon,
  localized title/status and prompt and a `<progress>` bar plus status bound to
  `NotificationData`): it is updated with `UpdateWithTagAndGroup`, removed via
  `History().RemoveGroupedTagWithId` when the job stops or notifications are
  off, honours `ToastNotifier::Setting()`, and stops updating after
  `NotificationNotFound` (user dismissed or clicked an action). Cancel/body/apply
  activations are protocol URIs (`wallpaperai:cancel/<job_id>`,
  `wallpaperai:open`, and the completion toast's apply/undo actions)
  registered under HKCU/HKLM Classes; the Shell launches
  `WallpaperAIUserAgent.exe --toast-action <uri>` which sends
  `CancelGeneration { job_id }`, `ApplyJobWallpaper { job_id }`, restores the
  previous wallpaper, or opens the GUI. Unpackaged toast delivery
  requires the `WallpaperAI.Desktop` AUMID registration and a Start Menu
  shortcut carrying `System.AppUserModel.ID`; the installer/`install-app.ps1`
  stamp the shortcut, `--register-toast` writes the keys, and the agent
  self-heals both at startup (per-user fallback shortcut only if the common
  shortcut is missing or lacks the AUMID).

### Data directory resolution

- Shared data (all users, service, agent, GUI): `%ProgramData%\WallpaperAI\`
  (`settings.json`, `wallpaper.db`, `models/`, `loras/`, `logs/`, `tmp/`).
  Override for tests: `WALLPAPER_AI_DATA_DIR` (images then go to
  `<override>\images`).
- Per-user data: only generated images in
  `C:\Users\<user>\Pictures\Wallpaper AI\`. Legacy `%LocalAppData%\WallpaperAI`
  data is migrated automatically on service start (DB/settings paths rewritten).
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
- Cancellation: a generation thread runs the blocking engine call; the control
  thread keeps reading stdin, sets the cancel flag and invokes the lock-free
  native `sd_cancel_generation` entry point, which the engine checks during
  loading, compilation, sampling and (on CPU) between graph nodes. `ProbeModel`
  runs on its own thread instead of blocking the control loop. The service
  gives a cancelled job a 4 s grace period, then kills and restarts the worker
  if it does not stop; cancelled jobs never decode/save an image or fall back
  to the CPU.
- Service disconnect: when stdin reaches EOF (the service process died), the
  worker sends itself `Cancel` for any active job, waits for the generation
  thread to stop, drops the worker/event sender so the stdout writer can finish
  and exits. This prevents an orphaned worker from staying alive with the loaded
  model after a service crash (see `docs/TEST_RESULTS.md` test 5a).
- Resource policy (`types.rs`, `state.rs`, `runner.rs`): before queueing and
  again before spawning the engine the service evaluates a fresh memory
  decision (`evaluate_gpu_memory` / `evaluate_cpu_memory`). A GPU attempt needs
  a matching backend device with known free VRAM, enough VRAM for its
  working-memory estimate (scaled per pixel) plus at least a quarter of the
  model weights resident and a 256 MB reserve, and enough free host RAM for the
  working memory plus any weights the engine will offload (`auto_fit`) and the
  same reserve. The GPU engine always runs with `auto_fit` and VAE tiling above
  1 megapixel on every backend; GPU attempts also pass a small reserve
  (`max_vram`) so full-power jobs keep breathing room. If the GPU cannot fit,
  the attempt falls back to CPU only when the CPU engine is installed and free
  RAM covers the full CPU estimate (working memory + all weights + 256 MB); if
  neither backend fits, the job is refused with an explicit message instead of
  being queued. A memory or engine failure during a GPU attempt (preflight,
  out-of-memory error, worker crash or watchdog timeout) retries once on the
  CPU with a fresh worker; the retry is attempt-local, so the stored
  `params.backend` preference is not overwritten and later jobs try the GPU
  again. Quiet jobs are additionally restricted to the lowest `quiet_threads`
  of `cpu_cores` (sent as `affinity_mask`), run at
  `BELOW_NORMAL_PRIORITY_CLASS`, enable VAE tiling and `auto_fit`, pass
  `quiet_gpu_limit_mb` as `max_vram` on GPU backends, and are rejected when
  their estimated working memory exceeds the quiet memory budget. The runner
  watchdog tracks job phases: 120 s to start, 900 s for model loading (loading
  progress never extends or shortens it), and a sampling stall limit of 180 s
  on GPU backends or 600 s on CPU. Background schedules defer memory refusals
  (retrying every 30 s within the 15-minute grace window) instead of consuming
  the occurrence; lock/idle triggers likewise retry without burning their
  cooldown. When the presence policy says the user is away or the desktop is
  locked (with the user still signed in), background jobs are boosted: full
  threads, all selected cores, normal priority, no quiet tiling (large GPU
  outputs still tile) — every memory check still applies. To apply the
  full-power boost the quiet flag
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
  agent synchronises a real Windows 11 system toast hosted by Windows Shell.
  The toast displays the application icon, a localized title (`Quiet
  generation`/`Background generation` or their Russian equivalents),
  prompt, live stage/step/elapsed status and a native `<progress>` bar
  (determinate while sampling steps are reported, indeterminate for
  queued/loading/starting/cancelling) plus a native localized `Cancel` action;
  its text follows `AgentActions.notification_language` (`"ru"`/`"en"` from the
  poll response). The toast XML is posted through
  `ToastNotificationManager::CreateToastNotifierWithId` under AUMID
  `WallpaperAI.Desktop` and data-bound values are refreshed with
  `ToastNotifier::UpdateWithTagAndGroup` (tag `wai-progress`, group
  `wallpaperai`, throttled, monotonic sequence numbers). Clicking Cancel
  activates `wallpaperai:cancel/<job_id>`; clicking the toast body activates
  `wallpaperai:open`; the registered protocol command runs
  `WallpaperAIUserAgent.exe --toast-action <uri>`, which validates the URI and
  sends `CancelGeneration { job_id }`, `ApplyJobWallpaper { job_id }`, restores
  the previous wallpaper, or opens the GUI. The progress toast is removed
  when the job finishes, fails, is cancelled, notifications are turned off, the
  system toast setting is not `Enabled`, the service is lost or the agent
  exits. Manual foreground generation in the open GUI window does not show a
  toast. The tray's Generate actions do not show an immediate "started" balloon
  any more. When a background/quiet job completes, the service queues a
  localized `Notify` action; the agent renders it as a separate completion toast
  (tag `wai-done`) with the application icon and the generated image as a hero
  preview. When the desktop was updated, the toast carries an `Отменить
  применение` / `Undo apply` button (`wallpaperai:undo`) that restores the
  previously captured wallpaper. When the image was generated without being
  applied, or only the lock screen was updated, the toast instead carries an
  `Установить обои` / `Set wallpaper` button; clicking it invokes
  `ApplyJobWallpaper` so the service queues the desktop apply and replaces the
  completion toast with a localized `Wallpaper updated` / `Обои обновлены`
  toast that keeps the preview and now offers the undo button. If the native
  toast is unavailable or disabled, the agent falls back to a tray balloon with
  the localized title/body (without image/button).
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

- **Stack**: Tauri 2 on Microsoft Edge WebView2, hosting a static,
  framework-free HTML5/CSS3/ES-module frontend. The Rust side
  (`crates/wallpaper-gui/src/main.rs`) is a thin bridge: it never renders UI
  and keeps no business state. All views, state, polling, form validation and
  localization live in `crates/wallpaper-gui/webui/`; all business logic lives
  in the service. `tauri.conf.json` (`frontendDist: "webui"`,
  `withGlobalTauri: true`, identifier `ai.wallpaper.desktop`) and
  `capabilities/default.json` (`core:default` only) require no Node.js,
  bundler, CDN or network access at build or run time. The assets are embedded
  into the binary by Tauri's `custom-protocol` feature, enabled by default in
  `crates/wallpaper-gui/Cargo.toml`, so a plain `cargo build --workspace`
  produces a self-contained executable (Tauri 2 requires Rust 1.92 or newer).
- **Rust bridge commands** (`#[tauri::command]`, called from JS through
  `window.__TAURI__.core.invoke`): `ipc` (forwards one JSON `Request` frame
  over `\\.\pipe\WallpaperAI` with a clamped timeout and returns the `Response`
  frame), `bootstrap`, `app_ready`, `quit_app`, `set_close_to_tray`,
  `window_action` (minimize / maximize / close / start_drag / state),
  `service_state`, `start_service`, `ensure_agent`, `pick_file`, `save_image`,
  `copy_text`, `copy_image`, `open_path`, and the application-update commands
  `update_status`, `update_check`, `update_download`,
  `update_cancel_download`, `update_discard`, `update_install`. Errors are
  returned as `unavailable|timeout|service:<msg>|invalid:<msg>|protocol:<msg>`.
  Native file dialogs use `rfd`, the clipboard uses `arboard`, revealing files
  uses Explorer. The Tauri event system and JS window API are not exposed.
- **Images**: a custom `wallpaper` URI protocol serves validated local files
  to the webview as `http://wallpaper.localhost/<hex-encoded UTF-8 path>`
  (the CSP `img-src` allows only `'self'`, `data:`, `blob:` and that origin).
  `?w=<64..2048>` returns a cached JPEG thumbnail (aspect preserved, longest
  side `w`, `Cache-Control: public, max-age=86400`) generated with
  `image::open().thumbnail().write_to(JPEG)`; full images are sent `no-cache`
  and errors `no-store`. Image previews never load remote resources.
- **Window and chrome**: single frameless, resizable window (1440×900 initial,
  560×360 minimum) with a custom HTML title bar (brand, current page name,
  service status pill, command palette button, minimize / maximize / close).
  The icon is `crates/wallpaper-gui/icons/icon.ico`. Closing the window hides
  it to the tray when `close_to_tray` is enabled; the service keeps working
  either way. `--autostart`, `--minimized` and `--hidden` start the window
  hidden until the tray's show event or a second launch.
- **Single instance**: named mutex `Local\WallpaperAI.Gui`; a second launch
  signals `Local\WallpaperAI.GuiShow` and exits; `Local\WallpaperAI.GuiQuit`
  asks the running instance to leave the tray and exit.
- **Frontend layout** (`crates/wallpaper-gui/webui/`): `index.html` + classic
  `boot.js` fallback + module `js/app.js`. Core modules: `api.js` (invoke
  wrapper and error humanization), `store.js` (single state object,
  `subscribe`, events, `localStorage` UI preferences under
  `wallpaperai.ui.v2`, `sessionStorage` helpers), `router.js` (7 pages),
  `actions.js` (polling, settings, wallpaper apply, save helpers), `ui.js`
  (toasts, modals, drawers, confirm dialogs, menus, tooltips, clipboard and
  folder helpers), `components.js` (searchable select, tabs, segmented
  control, switches, range fill), `i18n.js`, `format.js`, `icons.js` (inline
  SVG sprite generated from `icons.svg`, 270 symbols). Each page is a
  self-contained module in `js/pages/` with optional styles in
  `styles/pages/`: `studio`, `history`, `schedules`, `settings`, `activity`,
  `setup`, `weather`. The design system lives in `styles/tokens.css` (warm
  paper light / deep ink dark themes, ember accent `#ff5c2b`, iris `#7557f0`),
  `base.css`, `components.css` and `shell.css`.
- **Pages**:
  - **Studio** — the generation workspace: model selector (default from
    Settings or a specific ready model), live job status with progress and
    ETA, large Generate button (`Ctrl+Enter`), 16:9 stage with the latest or
    selected preview, corner tools (fullscreen lightbox, details, reveal in
    folder), caption with prompt and tags, action bar (Set as wallpaper, Save
    a copy, copy image, copy prompt, details, folder, Generate again),
    auto-growing prompt composer with optional negative prompt and idea chips,
    collapsible parameter inspector (Size presets / width / height / swap,
    Steps, CFG, Seed, Sampler, Scheduler, backend, detected devices, LoRA
    selection up to 16 with weights, a collapsible VAE section (effective
    built-in / global / override VAE file via picker, "use built-in" reset for
    the global VAE, and Auto / Tiled / Full VAE decode mode), Quiet mode, Fit to
    desktop, Allow upscaling) and a Recent strip. The VAE section follows the
    LoRA draft/override pattern: `GenerationParams.vae_path` is `None` (use
    global `Settings.vae_path`, else model built-in), `Some("")` (force built-in
    regardless of global VAE) or `Some(path)`; `vae_decode` is `auto`
    (existing tiling rule: quiet or over 1 MP), `tiled` (always) or `full`
    (tile only when quiet). Schedules accept the same two fields. While a job
    runs, the Studio overlay hides the generic "Generating wallpaper" heading
    and shows the real pipeline stage (preparing worker, loading model,
    compiling, sampling, tiling, VAE encode/decode, audio decode, upscaling,
    saving); for paused jobs it shows the stage paused at, the concrete wait
    reasons (including the schedule's awaited conditions) and a "Continue
    anyway" action. Client-side validation mirrors
    `GenerationParams::validate` (prompt required, 8000 UTF-8 bytes per
    prompt, 64–8192 multiples of 8, 4096×4096 area cap, 1–150 steps, CFG
    0–30, LoRA weight −4..4, at most 16 LoRAs) and shows inline errors.
  - **History** — gallery of generated wallpapers with debounced text search,
    period and backend filters, adjustable thumbnail size, hover actions,
    details panel and a full-window lightbox with previous/next navigation,
    apply, save, copy, reveal, delete and a "Use parameters in Studio"
    hand-off. Deletion goes through `DELETE_HISTORY`.
  - **Schedules** — list of schedules with enable switch, next/last run,
    pause/resume all, run now, and a right-side drawer editor covering all six
    modes (`once`, `daily`, `weekly`, `seasonal`, `interval`, `idle`) with
    date, time and weekday controls (the `idle` "When idle" mode shows the
    idle-trigger conditions directly in the "When" section instead of a
    date/time), prompt choice for every mode (fixed
    prompt / negative prompt or a per-schedule random prompt list whose entries
    each have a required prompt and optional negative prompt), parameter
    overrides, model/backend/LoRA overrides and launch conditions (idle, lock,
    CPU/RAM/GPU thresholds, quiet mode, apply wallpaper). All enabled launch
    conditions are checked together; the GPU threshold is unavailable and
    cleared when the selected backend is CPU. Drawer conditions also explain
    that they are combined (AND). The list row's next-run column switches from
    the countdown to an animated ring and "Generating now" while a job for that
    schedule is running, returning to the countdown afterwards. Automatic
    condition failures surface concrete `ServiceStatus.schedule_waits` reasons
    (idle/lock/CPU/GPU/RAM/busy/battery/memory) in the row; saving an edit
    preserves an existing valid `next_run_at` and never touches a running job,
    while "Run now" is a manual foreground-priority run that bypasses
    automatic conditions/preemption/battery waits (hard feasibility errors are
    still returned).
  - **Activity** — Overview (service, worker, scheduler and agent status, job
    counters, system and app resource monitors), Queue (running and queued
    jobs with progress, real stage labels and cancel; paused background jobs
    show the stage paused at, localized wait reason and a "Continue anyway"
    action that bypasses non-resource waits such as user activity, scheduler
    pause or battery policy while keeping CPU/GPU/RAM limits and refusing with
    the concrete RAM reason when resources are insufficient; finished jobs can
    be removed or loaded into Studio as an editable scenario with prompt,
    parameters, VAE settings and LoRAs) and Logs
    (live-tail console with follow mode, copy, refresh and open-folder
    actions). The sidebar Studio item shows a rotating spinner while a
    generation started from Studio is running or queued.
  - **Settings** — 11 categories (General, Appearance, Models, LoRA,
    Generation, Wallpaper, Performance, Background, Storage, Advanced, About)
    with collapsible advanced groups, dirty tracking and a sticky save bar,
    live theme preview, model import/probe/removal, LoRA import/removal and
    restart onboarding.
  - **Setup** — three-step onboarding (language, model import, parameters)
    shown while `first_run_done` is false; **Weather** — an explicit,
    non-interactive placeholder for planned weather scenes.
- **State and polling**: the frontend owns all UI state. A global 1.2 s tick
  calls `GET_STATUS` + `GET_JOBS`; every 5th tick refreshes schedules,
  monitors, logs, system/app metrics and the Windows service state; every
  15th tick refreshes models, LoRAs and history. Job completion and failure
  are derived from the polled status/jobs and surface as toasts, previews and
  history updates. Service and agent reconnection retries are throttled
  (15 s / 8 s). When the service is unreachable the UI stays interactive,
  shows an offline banner and disables service-dependent actions, resuming
  automatically on the next successful response.
- **Localization and themes**: `i18n.js` registers a `common` namespace plus
  one namespace per page, each with complete English and Russian bundles
  (navigation, validation, toasts, dialogs and empty states).
  `Settings.language` (`auto`, `en`, `ru`) resolves `auto` through
  `api.systemLanguage()`; switching language re-renders the current page
  without a restart and updates `<html lang>`. Dates and numbers are formatted
  with `Intl` for the active locale. `Settings.theme` (`system`, `light`,
  `dark`, plus light palettes `sepia`, `rose`, `slate` and dark palettes
  `forest`, `ocean`, `aurora`) is applied through `<html data-theme>` and
  `<html data-theme-base>` (resolved light/dark base for previews and system
  resolution); `system` follows Windows `AppsUseLightTheme` from the periodic
  settings/status refreshes, so toggling Windows dark mode updates the window
  without a restart. Unknown theme ids fall back to `system`;
  `scripts/check-themes.mjs` verifies CSS brace balance, token coverage, WCAG
  contrast and EN/RU/theme-id parity. `Settings.season_override` (`auto` or a
  season) resolves to the effective season (calendar + hemisphere, or the
  explicit override) for both the Settings "Auto (season)" label and seasonal
  schedule prompt selection.
- **Save image / delete**: "Save a copy" invokes the bridge `save_image`
  command (`rfd` native save dialog with a PNG filter, creating the target
  folder and appending `.png` only when the chosen name has no extension);
  confirm dialogs guard destructive actions (history and schedule deletion);
  toasts report success or the humanized error.
- **Application updates** (`crates/wallpaper-gui/src/update.rs`, Settings →
  About): strictly user-initiated. "Check for updates" fetches the public
  GitHub releases list (`api.github.com/repos/argenalmaz00/WallpaperAI/releases`)
  with WinHTTP (manual redirects, 5-hop limit, HTTPS-only URL validation) and
  compares the newest stable release tag with the running version; an empty
  list shows "no published updates yet", HTTP 403/429/404/network errors are
  reported separately. "Download update" fetches the release asset (prefers
  `WallpaperAI-Setup.exe`, else a `*setup*`/`*installer*.exe`; hosts limited to
  `github.com`, `objects.githubusercontent.com`,
  `release-assets.githubusercontent.com`, `github-releases.githubusercontent.com`)
  in a worker thread to `%ProgramData%\WallpaperAI\updates\` (honouring
  `WALLPAPER_AI_DATA_DIR`), showing progress and supporting cancel. The file is
  written as `.part`, checked against the asset size and GitHub `digest`
  (`sha256:…`, when present) with a built-in SHA-256 plus a PE `MZ` header
  check, then renamed and recorded in `updates/state.json`; the download stays
  available across GUI restarts and can be deleted. "Install update" re-verifies
  the file, asks the service `UPDATE_INSTALL_GUARD { lock: true }` (refused
  during generation/queue or when an enabled schedule is due or runs within 10
  minutes; the concrete reason is shown and the file is kept for retry), then
  launches the installer via `ShellExecuteW("runas")`. If an existing
  Wallpaper AI installation is found (Inno Setup uninstall key or
  `%ProgramFiles%\WallpaperAI\WallpaperAI.exe`), it passes
  `/SILENT /SP- /NOCANCEL /NORESTART /WAIUPDATE=1`: the wizard pages are
  skipped, but the installation progress window stays visible, errors are not
  suppressed and the installer relaunches the app after a successful update.
  When no existing installation is found, no flags are passed and the normal
  installer welcome wizard opens. The GUI releases model memory and exits;
  on launch failure it calls `CANCEL_UPDATE_INSTALL` and stays open.
- **History retention**: `Settings.history_limit` (default 100, `0` =
  unlimited, sanitized to `0..=100000`) caps retained history.
  `Db::prune_history(keep)` removes rows beyond the newest `keep` ordered by
  `created_at DESC, rowid DESC` and returns them;
  `AppState::enforce_history_limit()` deletes their files only when the stored
  path is under `images_dir()` and logs the count. It runs at service startup,
  in `update_settings`, and after `runner::complete_job` writes a history
  record; the GUI refreshes History on the next poll and falls back to a newer
  preview if the shown image was removed.

## Scheduler

- `wallpaper-scheduler` computes `next_run` in local time from the stored
  `Schedule` fields (`mode`, time, date, weekday mask, interval, season,
  quiet, apply, enabled). Prompt resolution is independent of the timing mode:
  when `params.prompt_list` is non-empty one valid entry is picked uniformly
  at random together with its `negative_prompt`; otherwise the fixed
  `Schedule.prompt` is used (except a `seasonal` schedule with an empty fixed
  prompt, which uses the built-in seasonal prompt for its season/hemisphere).
- Modes: `once` (specific date and time), `daily`, `weekly`, `seasonal`
  (auto season from calendar/hemisphere or forced season), `interval` (every
  N minutes; jobs default to quiet mode), `idle` (idle-trigger schedule:
  `next_run` is always due; the scheduler loop gates it on `require_idle` with
  `min_idle_minutes`, CPU/GPU/RAM limits and optional `require_locked`, with a
  locked desktop also counting as idle; after a run it waits a 30-minute
  cooldown, and condition failures/memory refusals retry indefinitely instead
  of skipping; jobs default to quiet mode). Randomness is a prompt choice, not
  a timing mode: the separate `random` timing mode was removed and legacy rows
  with `mode: "random"` are migrated to `interval` (see below).
- Prompt choice applies to every timing mode: a fixed prompt / negative
  prompt, or a non-empty `params.prompt_list` of
  `SchedulePrompt { prompt, negative_prompt }` entries. Every entry prompt
  must be non-empty (trimmed) and prompt/negative prompt values are capped at
  8000 UTF-8 bytes; an empty fixed prompt is rejected for every mode except
  `seasonal` (which keeps the built-in seasonal prompt fallback). For example,
  an `interval` schedule with neither a fixed prompt nor a list entry is
  therefore invalid.
  Negative prompt precedence per run: chosen entry negative (non-empty
  trimmed) > schedule negative (non-empty trimmed) > global
  `settings.negative_prompt`. Idle/lock background triggers (no schedule) use
  the fixed global `settings.prompt` / `settings.negative_prompt`.
- `RunScheduleNow` creates a manual run (`GenerationParams.manual = true`,
  `is_background() == false`, priority 0) that bypasses automatic conditions,
  preemption, battery policy and user-switch cancellation while keeping the
  schedule's model/backend/prompt/options and schedule metadata; hard
  feasibility errors (missing model, invalid params, memory refusal) are
  returned to the caller. It does not change the next scheduled run.
  Automatic ticks publish per-schedule blocking reasons in
  `ServiceStatus.schedule_waits = [{schedule_id, key, detail}]`, retained
  across the 30 s retry and cleared when the schedule fires, is skipped,
  disabled or not due. Saving an existing schedule preserves stored `id`,
  `created_at`, `last_run_at` and an existing valid `next_run_at` (mode/time
  edits apply from the following run; `next_run_at` is recomputed only on
  enabled transition or when missing/invalid, and cleared on disable); saving
  never cancels or restarts a running job. `PauseScheduling` stops automatic
  enqueueing while manual generation and manual run-now still work.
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
  function over `RunConditions` (require idle + minutes, require locked,
  `locked_counts_as_idle` for the idle schedule mode, max CPU %, min free RAM
  MB, max GPU %) and `ConditionInput` (user signed in, paused, busy, locked,
  idle seconds, battery, CPU %, free RAM, optional GPU %). All enabled
  conditions are ANDed; GPU is disabled (threshold treated as off) when the
  effective backend for the schedule is CPU. A positive GPU
  threshold requires a measurement: unavailable/non-finite GPU utilization or
  load above the limit returns a `GPU load ...` error (fail-closed for
  explicit schedule limits). The scheduler loop calls it
  before every automatic enqueue. A failed condition defers the run (retry
  every 30 s, logged); after the 15-minute grace window the occurrence is
  skipped, `last_run_at` updated and the next run computed (once-schedules are
  disabled); `require_locked` schedules wait for the lock while a user is
  signed in. Idle-mode schedules never skip: they wait indefinitely for their
  conditions, keep their 30-minute cooldown after each run, and back off 10
  minutes on a hard enqueue error. Battery policy postpones by 10 minutes as
  before.
- Background triggers (idle and lock) live in `loops.rs` and go through the
  same evaluator before `enqueue_job`. The lock trigger fires on a real
  unlocked→locked transition (`presence.has_user && presence.locked`) when
  `settings.lock_generation_enabled` is on, checks paused/busy/battery/CPU/RAM
  plus the idle GPU threshold on non-CPU backends, retries while locked, and
  has a 5-minute cooldown; `source = "lock"` jobs are background jobs
  (boosted to full power while locked and cancelled on a user switch). Idle
  generation (`source = "idle"`) keeps its existing 30-min spacing and
  full-power boost while away, and likewise requires GPU load at or below
  `settings.idle_gpu_below` (skipped on CPU backend). Automatic idle/lock
  triggers are fail-open when GPU counters are unavailable: an unreadable GPU
  sample skips the threshold instead of blocking existing idle/lock generation.
- GPU sampling for conditions lives in `appmetrics.rs`: PDH
  `\GPU Engine(*)\Utilization Percentage` is summed across all engine
  instances and clamped to 0–100%; `gpu_tick_sample(worker_pid)` collects PDH
  once per 5 s tick and derives both the system total (NVML device-wide
  fallback only when PDH is unavailable or zero) and the external total
  (PDH-only: raw total minus raw worker instances, then clamped 0–100; NVML is
  never used because it includes the worker itself). One PDH snapshot per tick
  avoids rate-counter delta noise between consecutive collections.
- Mid-generation background preemption: while automatic generation is
  running, the 5 s background loop inspects the active job. Only background
  jobs (`GenerationParams::is_background()`: quiet/scheduled/idle/lock/tray)
  are eligible; manual Studio generation is never paused or auto-cancelled.
  When `settings.preempt_enabled` is on, the controller samples user presence
  using the session-aware `presence.idle_secs` (`preempt_on_user_activity`:
  signed-in, unlocked, idle below `away_minutes`), scheduler pause, battery
  policy (`pause_on_battery`), and
  external/system pressure: CPU above `preempt_max_cpu_percent` (minus the
  worker's own normalized CPU usage), GPU above `preempt_max_gpu_percent`
  (PDH external usage, ignored for CPU backend; unavailable measurement is
  treated as no GPU pressure), or free RAM below `preempt_min_free_ram_mb`.
  Worker CPU is sampled every tick so the external CPU subtraction uses a
  fresh window (unavailable own-CPU data never triggers a self-pause). Any
  soft pressure for two consecutive ticks (10 s) sends `Pause`; if the worker
  did not enter `paused` (failed/ignored suspend), the controller re-arms and
  retries after two ticks while pressure persists. When pressure clears for
  two consecutive ticks while `stage == "paused"`, it sends `Resume`. A paused
  background job is also resumed once if preemption is disabled or the job is
  no longer preemption-eligible, so it cannot stay suspended forever. `Pause`
  OS-suspends the worker process
  (`NtSuspendProcess`) so in-memory generation progress is preserved and CPU
  usage drops; the job stays `Running` with `stage = "paused"` (persisted and
  shown in Activity), the watchdog phase/cancel deadlines are shifted by the
  paused duration on resume (`NtResumeProcess`), and the same generation
  continues. Critical free RAM below `preempt_critical_free_ram_mb`
  immediately sends `PreemptCancel`: a paused worker is resumed first, then
  cancelled through the normal cancel path, and the job error records
  `Cancelled automatically: <reason>`; output from a cancelled job is
  discarded. If a user cancel is already pending, `PreemptCancel` is ignored
  so the user's cancellation reason is preserved. A user can override a paused
  background job via `CONTINUE_JOB` (`AppState::continue_job` -> `JobCommand::
  Resume` with `Job.resume_override = true`): the override is checked against
  the soft/critical free-RAM thresholds (refused with the concrete reason
  below `preempt_min_free_ram_mb`, cancelled below
  `preempt_critical_free_ram_mb`), and while active it suppresses only
  non-resource preemption reasons (`user-active`, `scheduler-paused`,
  `battery`) — `external-cpu`, `external-gpu` and `low-ram` still pause the
  job, so PC resource protection remains in force. Pause snapshots record
  `wait_reasons` and `stage_before_pause` for UI display, and background
  preemption ignores stale records. Cancel/Shutdown/Restart/
  ReleaseMemory commands also resume a suspended worker before graceful
  cancellation. Pause/Resume/Cancel are
  logged once per transition. New settings fields default to
  `idle_gpu_below = 20`, `preempt_enabled = true`,
  `preempt_on_user_activity = true`, `preempt_max_cpu_percent = 35`,
  `preempt_max_gpu_percent = 35`, `preempt_min_free_ram_mb = 1024`,
  `preempt_critical_free_ram_mb = 512`; the Settings → Background UI exposes
  them and disables GPU fields with a hint when the global backend is CPU;
  on CPU those GPU thresholds are cleared and saved as `0` and skipped by
  validation. The title-bar status pill and Activity queue show a non-busy
  paused state (“Paused — waiting for conditions”) for `stage = "paused"`.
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
  `language` defaulting to `auto`, `history_limit` defaulting to `100`, and
  the idle/preemption fields `idle_gpu_below`, `preempt_enabled`,
  `preempt_on_user_activity`, `preempt_max_cpu_percent`,
  `preempt_max_gpu_percent`, `preempt_min_free_ram_mb`,
  `preempt_critical_free_ram_mb`).
  Legacy schedule data is migrated by `Schedule::normalize_legacy` on DB load
  and before schedule save: the removed `mode: "random"` timing mode becomes
  `interval`, and legacy `params_json` keys `categories` and `custom_prompt`
  are read only for migration (`custom_prompt` becomes the fixed prompt,
  `custom:` category entries become `prompt_list` entries, built-in category
  names are dropped, and both legacy keys are never serialized back). Legacy
  settings keys `random_categories` / `random_custom_prompts` are ignored on
  load and disappear on the next save.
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
- Release executables (`WallpaperAI.exe`, `WallpaperAIService.exe`,
  `WallpaperAIUserAgent.exe`, `WallpaperAIInferenceWorker.exe`, `tools\wai-cli.exe`)
  and `WallpaperAI-Setup.exe` are Authenticode-signed by `scripts\build.ps1`
  through `scripts\sign.ps1` when a code-signing certificate is available, and
  verified after signing. See `docs\SIGNING.md` for the local self-signed
  certificate, certificate resolution, timestamping/fallback and real
  certificate options.
