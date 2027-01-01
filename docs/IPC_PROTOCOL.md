# IPC protocol

Two local-only protocols exist. Neither binds a network socket.

## 1. Control pipe (GUI / agent <-> service)

- Pipe name: `\\.\pipe\WallpaperAI` (`wallpaper-core::PIPE_NAME`).
- Transport: Windows named pipe in byte mode; the service creates one server
  instance per accepted connection (`NamedPipeServer` via Tokio).
- The pipe's security descriptor grants access to authenticated local users;
  remote access is not supported.
- Only one service process owns the pipe: the owning instance is created first
  with `FILE_FLAG_FIRST_PIPE_INSTANCE` before state/DB initialization. A
  duplicate `WallpaperAIService` that cannot claim the pipe while the owner
  answers `Ping` logs one warning and exits without starting a second
  scheduler/runner. Transient pipe create/connect failures retry with
  exponential backoff (0.5 s up to 30 s) and rate-limited logs.
- Framing: each message is a 4-byte little-endian length (`u32`) followed by
  that many bytes of UTF-8 JSON. Maximum message size is 8 MiB
  (`MAX_IPC_MESSAGE_SIZE`) to bound memory use. Binary images are never sent
  over IPC; only local paths/history ids.
- One request produces one response. `Request` is tagged by `"cmd"`, `Response`
  by `"kind"` (both `SCREAMING_SNAKE_CASE`). See
  `crates/wallpaper-ipc/src/protocol.rs`.
- Because the service creates the next listening pipe instance right after
  accepting a client, a client that opens the pipe in that short window gets
  `ERROR_PIPE_BUSY` (231). The shared client transport retries that error
  every 20 ms for up to 3 seconds before reporting the service as unavailable,
  so concurrent GUI/agent/CLI polling does not produce spurious failures
  (`crates/wallpaper-ipc/src/transport.rs`). Other open errors (for example the
  service is not running) are reported immediately.

### Requests

| `cmd` | Fields | Response |
| --- | --- | --- |
| `PING` | — | `PONG { version }` |
| `GET_STATUS` | — | `STATUS { status: ServiceStatus }` |
| `GET_MODELS` | — | `MODELS { models, models_dir }` |
| `IMPORT_MODEL` | `path` | `MODELS` (updated library) or `ERROR` |
| `REMOVE_MODEL` | `model_id` | `MODELS` or `ERROR` |
| `GET_DEVICES` | — | `DEVICES { devices }` |
| `GET_SETTINGS` | — | `SETTINGS { settings }` |
| `UPDATE_SETTINGS` | `settings` | `SETTINGS { settings }` |
| `GENERATE_IMAGE` | `params: GenerationParams`, optional `priority` | `JOB { job }` |
| `CANCEL_GENERATION` | `job_id` | `JOB` or `OK` |
| `RETRY_JOB` | `job_id` | `JOB` |
| `REMOVE_JOB` | `job_id` | `OK` |
| `GET_JOBS` | optional `limit` | `JOBS { jobs }` |
| `PAUSE_SCHEDULING` | `paused: bool` | `OK` |
| `GET_HISTORY` | `query: HistoryQuery` (search text, limit, offset) | `HISTORY { items }` |
| `DELETE_HISTORY` | `id`, optional `delete_file` | `OK` |
| `GET_SCHEDULES` | — | `SCHEDULES { schedules }` |
| `CREATE_SCHEDULE` | `schedule` | `SCHEDULES` |
| `UPDATE_SCHEDULE` | `schedule` | `SCHEDULES` |
| `DELETE_SCHEDULE` | `id` | `SCHEDULES` |
| `RUN_SCHEDULE_NOW` | `id` | `JOB` or `OK` |
| `APPLY_WALLPAPER` | `path`, optional `fit`, optional `monitor_id`, optional `target` | `OK` (queued for agent) |
| `APPLY_JOB_WALLPAPER` | `job_id` | `OK` (queues a desktop apply of the completed job's image and replaces its completion toast) or `ERROR` (`not_found`) |
| `RESTORE_PREVIOUS_WALLPAPER` | — | `OK` |
| `RESTART_WORKER` | — | `OK` (or `ERROR` while a job is active) |
| `GET_LOGS` | optional `lines` | `LOGS { lines }` |
| `GET_SYSTEM_METRICS` | — | `METRICS { metrics }` (whole-PC CPU/RAM/disk) |
| `GET_APP_METRICS` | — | `APP_METRICS { metrics: AppMetrics }` (backend service + worker only) |
| `AGENT_POLL` | `poll: AgentPoll` (`user`, `session_id`, `monitors`, optional `ack`, `ping_only`, `idle_secs`, `session_locked`) | `AGENT_ACTIONS { actions, scheduler_paused, notification_job?, notification_language }` |
| `PROBE_MODEL` | `model_id` | `PROBE_RESULT { ok, model_name, message }` |
| `GET_MONITORS` | — | `MONITORS { monitors }` |
| `GET_LORAS` | — | `LORAS { loras, loras_dir }` |
| `IMPORT_LORA` | `path` (local file ≥ 4 KB, `.safetensors`/`.ckpt`/`.pt`/`.pth`/`.gguf`/`.bin`) | `LORAS` (copied into the library) or `ERROR` |
| `REMOVE_LORA` | `lora_id` | `LORAS` or `ERROR` (`busy` when a running/queued job uses it) |
| `SET_MODEL_LORAS` | `model_id`, `loras: [{ lora_id, weight }]` (empty list clears) | `MODELS { models, models_dir }` or `ERROR` |
| `UPDATE_INSTALL_GUARD` | optional `lock` (default `false`) | `UPDATE_INSTALL_GUARD { guard: UpdateInstallGuard }` |
| `CANCEL_UPDATE_INSTALL` | — | `OK` (releases an install lock) |

`UpdateInstallGuard` is `{ allowed, reason, minutes_until_run?, detail }`.
Installation of an application update is refused while a job is active or
paused (`reason: "generation"`), while jobs are queued (`"queue"`), or when an
enabled schedule is due/overdue or runs within the next 10 minutes
(`"schedule"`, with `minutes_until_run` and the schedule name in `detail`).
An enabled `idle` schedule without a computed next run is refused
conservatively as `"schedule_idle"`. With `lock: true` and an allowed result
the service atomically takes a 5-minute install lock: `GENERATE_IMAGE` is
rejected and the scheduler skips ticks (and cannot enqueue due schedules) until
`CANCEL_UPDATE_INSTALL` or the lock expires (the installer restarts the
service, which clears it).

Errors use `{ "kind": "ERROR", "code": "...", "message": "..." }`, for example
`invalid_request`, `not_found`, `busy`, `model_error`.

### Schema extensions for LoRA, desktop fit, per-schedule prompts/options and run conditions

- Per-schedule prompts: `Schedule.prompt` / `Schedule.negative_prompt` hold the
  fixed prompt pair; `ScheduleParams.prompt_list: Vec<SchedulePrompt>` (default
  empty) holds a per-schedule random prompt list with
  `SchedulePrompt { prompt, negative_prompt }` (both strings, default empty;
  `prompt` is required when listed). For every timing mode, one valid entry is
  picked uniformly at random per run with its `negative_prompt` (non-empty
  trimmed) taking precedence over the schedule then the global negative
  prompt. Legacy `Schedule.mode: "random"` is migrated to `"interval"` on DB
  load and before schedule save (`Schedule::normalize_legacy`), since
  randomness now lives only in the prompt list. Legacy
  `ScheduleParams.categories` / `custom_prompt` keys are read only for
  deserializing old rows by the same migration (`custom_prompt` becomes the
  fixed prompt, `custom:` categories become `prompt_list` entries, built-in
  categories are dropped) and are never written back. Legacy
  `Settings.random_categories` /
  `random_custom_prompts` keys are ignored on load and omitted on save.
- Extension fields (all optional/serde-defaulted so older payloads stay
  valid): `GenerationParams` adds `loras: Vec<LoraRef { lora_id, path, weight }>`,
  `use_model_loras: bool` (default `false`; when `true` the service merges the
  LoRAs inherited by the resolved model in front of `loras`, explicit entries
  win for the same adapter, then stores the resolved list with the flag reset),
  `fit_to_desktop`, `allow_upscale`, `target_width`, `target_height`;
  `ModelRecord` adds `loras: Vec<LoraRef>` (adapters inherited by the model,
  `path` empty, up to 16, weight −4..4). Bindings live in the SQLite table
  `model_loras (model_id, lora_id, weight, position)`; `SET_MODEL_LORAS`
  replaces them (only adapters present in the library and not `missing` /
  `unsupported` are accepted; deleting a LoRA or a model removes its bindings).
  Schedules with `loras: None` inherit model LoRAs on top of
  `settings.default_loras`; tray/idle/lock background jobs do the same. The
  Studio always sends its explicit list with `use_model_loras: false`;
  `ScheduleParams` adds `backend: Option<String>` (`None` = global setting,
  `"auto"` = installed-engine preference, or `cpu`/`vulkan`/`cuda`; an explicit
  `cuda` falls back to the next installed engine — Vulkan, then CPU — when no
  CUDA engine is installed or when the installed CUDA engine exposes no usable
  CUDA device in the active session, and history records the engine that
  actually ran),
  `model_id: Option<String>`, `loras: Option<Vec<LoraRef>>` (`None` = global
  `settings.default_loras`, `Some([])` = no LoRA), `require_idle`,
  `min_idle_minutes`, `require_locked`, `max_cpu_percent`,
  `min_free_ram_mb`. `Settings` adds `default_loras`, `auto_fit_desktop`
  (default `true`), `upscale_to_desktop` (default `false`),
  `lock_generation_enabled`. `GenerationParams.source` may be `"lock"` in
  addition to the existing values; `is_background()` treats it like `"idle"`.
- `RunScheduleNow` enqueues the schedule's job immediately (it does not
  re-evaluate the schedule's pre-run conditions, which gate automatic runs).
- The service rejects a `GENERATE_IMAGE` whose LoRA id is not in the library,
  whose LoRA file is missing, or whose `fit_to_desktop` target cannot be
  resolved; `ScheduleParams` are validated on create/update (`backend` value,
  LoRA count/weights, CPU range 0–100, idle minutes ≥ 1; every prompt-list
  entry needs a non-empty prompt and all prompts/negative prompts are limited
  to 8000 UTF-8 bytes; with an empty prompt list a fixed prompt is required
  for all modes except `seasonal`, which may stay empty for the built-in
  seasonal prompt). The `random` timing mode is no longer accepted on save
  (unknown/removed modes are rejected) and legacy rows are migrated to
  `interval` on load. Schedule create/update responses return the normalized
  schedules without legacy mode or prompt fields.

### Agent polling and wallpaper actions

The per-user agent polls `AGENT_POLL` periodically. The response
`AGENT_ACTIONS` carries `WallpaperAction` entries queued by the service
(`Apply { path, monitor_id, fit }`, `ApplyLockScreen { path }`,
`Restore { paths, fit }`,
`Notify { title, body, image_path?, undo_label?, apply_label?, apply_job_id? }`),
the current `scheduler_paused` value, an optional
`notification_job: Option<Job>` (`null` when absent, for backwards
compatibility), and `notification_language` (serde-defaulted `String`, `"ru"`
or `"en"`): the resolved notification language for the agent-side live
progress toast, derived from `Settings.language` (`auto` follows the Windows UI
language, falling back to English). When notifications are enabled in settings, the service fills
`notification_job` with the active job if it is a background job
(`GenerationParams::is_background()`: `quiet`, schedule, idle, lock or tray
sources), otherwise with the first queued background job; ordinary manual
foreground jobs are never reported, so the GUI's own Generate path produces no
toast. The agent mirrors this job into a real Windows 11 system toast
(`Windows.UI.Notifications`, ToastGeneric XML with the prompt, live status and
a data-bound `<progress>` bar) posted by Windows Shell under the registered
`WallpaperAI.Desktop` AUMID, and clears it when the field becomes `null` or on
service loss. Progress updates are sent with
`ToastNotifier.UpdateWithTagAndGroup(&NotificationData, tag, group)` and a
monotonic sequence number; if the toast was dismissed by the user or by clicking
its action (`NotificationNotFound`), it is not re-shown for the same job. The
native Cancel action activates `wallpaperai:cancel/<job-id>` and a body click
activates `wallpaperai:open`; both are handled by
`WallpaperAIUserAgent.exe --toast-action <uri>` (registered under
`HKCU\Software\Classes\wallpaperai` and `HKLM\Software\Classes\wallpaperai`).
Cancel sends the existing `CANCEL_GENERATION { job_id }` request; queued jobs
are removed from the queue and running jobs are marked `cancelling` and stopped
by the runner. Completion notifications arrive as a `Notify` action (localized
title/body, optional preview `image_path`, optional `undo_label`, optional
`apply_label` + `apply_job_id`); the agent shows them as a separate completion
toast, falling back to a tray balloon. `Notify.undo_label` is set only when the
desktop wallpaper was applied (`wallpaperai:undo` activates
`RESTORE_PREVIOUS_WALLPAPER`). For generated-only and lock-screen-only jobs the
action instead carries `apply_label` (`Установить обои` / `Set wallpaper`) and
`apply_job_id`; clicking it sends
`APPLY_JOB_WALLPAPER { job_id }`. The service validates that the completed job's
generated image exists, queues a desktop apply for it, and (when notifications
are enabled) replaces the completion toast with a localized `Wallpaper updated`
/ `Обои обновлены` `Notify` that keeps the preview image and carries
`undo_label`. Older senders omit the optional `Notify` fields and
`AgentActions.notification_language`; serde defaults keep those payloads valid.
`--register-toast
[<shortcut.lnk>]` (and the agent's startup self-heal) writes the per-user
AUMID/protocol keys and ensures a Start Menu shortcut carries
`System.AppUserModel.ID`.

The agent applies the wallpaper in the interactive session and reports results
through `AgentAck` (`action_id`, `ok`, `error`, `previous_paths`,
`previous_fit`) in its next poll: the first result travels in `ack` and any
additional batched results in `acks`, so an Apply ack carrying the previous
wallpaper is never lost when the same batch also carries `Notify`. This keeps
all SCM-visible work in the service while the actual desktop change happens in
the user's session.

`AgentPoll` also carries `idle_secs` (seconds since the last keyboard/mouse
input in the agent's session, from `GetLastInputInfo`) and `session_locked`
(desktop lock state from `WTSSessionInfoEx`). The service keeps the latest
poll per `session_id` and uses it for presence detection: a locked desktop with
a signed-in user, or `idle_secs >= away_minutes * 60`, boosts background jobs
to full power. New interactive sessions cancel background jobs of the previous
user immediately on their first poll; agents of other sessions receive no
wallpaper actions while another session owns the interactive desktop.

`ServiceStatus` (returned by `STATUS`) additionally includes `active_user`,
`active_session`, `session_locked`, `full_power_background` and
`presence_detail` (all optional/defaulted for backwards compatibility). Its
`worker` object (`WorkerStatus`: `alive`, `pid`, `stage`, `restarts`,
`loaded_model`, `engine_dir`, `last_error`) also carries optional `session_id`
— the Windows session the inference worker runs in (set when the service
launched it into an interactive user session, e.g. session 1; cleared when the
worker is not running).

`AppMetrics` (returned by `GET_APP_METRICS`, shown in the GUI bottom
collapsible "Backend monitor" panel) contains: `service_pid`, `worker_pid` (optional),
`cpu_percent` (sum of service+worker CPU time over all logical CPUs, 0–100),
`ram_used_mb` (working set), `ram_private_mb`, `disk_used_mb` (size of the
installed program folder plus the per-user data folder, cached ~10 s),
`disk_read_kbps`, `disk_write_kbps` (process I/O transfer counters), optional
`gpu_percent` (sum of Windows "GPU Engine" utilization for the two PIDs, 0–100;
`null` when the counter cannot be read), `gpu_note`, `backend` (effective
engine backend name, e.g. `cpu`) and `sampled_at`. The first call returns 0 CPU
and I/O rates because rates need two samples. `GET_SYSTEM_METRICS` remains the
separate whole-PC sampler used on the Status page.

### Diagnostic CLI

`crates/wallpaper-ipc/examples/wai-cli.rs` is a raw pipe client:

```text
wai-cli ping | status | settings | models | devices | jobs | history | schedules | logs | metrics | monitors | loras
wai-cli import-lora <path> | remove-lora <lora_id>
wai-cli set-model-loras <model_id> [lora_id[:weight] ...]   (no adapters clears the bindings)
wai-cli create-schedule <schedule.json> | update-schedule <schedule.json>
wai-cli generate "<prompt>" [--negative "..."] [--width N --height N --steps N --cfg F --seed N --quiet --backend auto|cpu|cuda|vulkan]
           [--model <model_id>] [--lora <lora_id[:weight]> ...] [--model-loras]
           [--fit [--upscale] [--target-width N --target-height N]]
wai-cli cancel <job_id> | retry <job_id> | remove-job <job_id>
wai-cli apply <image_path> | restore | pause <true|false>
wai-cli import-model <path> | probe-model <model_id> | remove-model <model_id>
wai-cli run-schedule <id> | delete-schedule <id> | delete-history <id> [--delete-file]
wai-cli restart-worker
wai-cli raw '<JSON request>'
```

Each command prints the service's JSON response (or a readable error) and
exits non-zero on failure. It is built as
`target\<profile>\examples\wai-cli.exe` and copied to `dist\WallpaperAI\tools`.

## 2. Worker protocol (service <-> inference worker)

`WallpaperAIInferenceWorker.exe --stdio` (default) communicates over stdin/stdout
using newline-delimited JSON (one object per line). stderr is inherited by the
service and captured into the service log.

Requests (tagged `"type"`):

| Type | Fields |
| --- | --- |
| `Generate` | `job_id`, `params: GenerationParams`, `model_path`, `engine_dir`, `threads`, `quiet`, `low_priority`, optional `device`, optional `vae_path`, optional `affinity_mask` (u64 bitmask of allowed logical CPUs, 0 = all), optional `vram_limit_mb` (quiet GPU cap in MB), `output_path` |
| `Cancel` | `job_id` |
| `ProbeModel` | `request_id`, `model_path`, `engine_dir`, `threads`, optional `device`, optional `vae_path` |
| `Ping` | — |
| `Shutdown` | — |

Events (tagged `"type"`):

| Type | Fields |
| --- | --- |
| `Ready` | `version`, `pid` |
| `Loading` | `job_id`, `backend` |
| `Progress` | `job_id`, `stage` (`loading`, `sampling`, ...), `step`, `total` |
| `Done` | `job_id`, `output_path`, `width`, `height`, `seed`, `model_name`, `backend`, `duration_ms` |
| `Error` | `job_id`, `message`, `cancelled` |
| `ProbeResult` | `request_id`, `ok`, `model_name`, `supported`, `message` |
| `Pong` | — |
| `Bye` | — |

Generation runs on a dedicated `sd-generate` thread while the worker's main
loop continues reading `Cancel`, `Ping` and `Shutdown`. Progress callbacks are
throttled and forwarded to the service, which updates the job and broadcasts
status to the GUI via its polling/metrics updates.

For a `Generate` request the worker:

- applies `SetProcessAffinityMask` for `affinity_mask` (when non-zero) for the
  duration of the job and restores the previous mask afterwards;
- switches to `BELOW_NORMAL_PRIORITY_CLASS` when `low_priority` is true;
- with `quiet: true` enables `auto_fit` and `vae_tiling.enabled` engine options,
  and on non-CPU backends passes `vram_limit_mb` (when set) as the `max_vram`
  engine option (GiB string, e.g. `"3.000"`). `params.vae_decode` selects VAE
  tiling: `auto` (default) tiles quiet jobs and outputs above 1 megapixel
  (e.g. 1920×1080), `tiled` always tiles, and `full` skips up-front tiling for
  non-quiet jobs (quiet jobs still tile for memory safety). The resolved
  top-level `vae_path` (from `params.vae_path` or the global `settings.vae_path`)
  is omitted/`null` for the model's built-in VAE and is part of the engine
  cache key, so a per-job VAE override reloads the cached engine;
- keeps the loaded engine cached when `(engine_dir, model_path, threads, quiet,
  device, vae_path, vram_limit_mb)` are unchanged. `Done.backend` is the engine
  actually used (`vulkan` when a `cuda` request fell back because the CUDA
  engine is absent or its device probe exposed no CUDA device), not the
  requested label. `--probe-devices --engine-dir engines\cuda` is also the
  probe the service uses to decide whether the installed CUDA engine is usable.

## 3. GUI activation events (GUI <-> GUI / agent)

- Named mutex `Local\WallpaperAI.Gui` ensures a single GUI instance.
- Named events `Local\WallpaperAI.GuiShow` (bring the window up) and
  `Local\WallpaperAI.GuiQuit` (ask the running GUI to exit). They are created
  per interactive session (`Local\`) and are not accessible across sessions
  without the same user.

## 4. Environment overrides used in tests

| Variable | Effect |
| --- | --- |
| `WALLPAPER_AI_HOME` | Installation root (binaries, `engines\`, worker search path). |
| `WALLPAPER_AI_DATA_DIR` | Per-user data directory override (`settings.json`, DB, images, models, logs). |
| `RUST_LOG` | `tracing` filter for console/stderr logs (e.g. `info`, `debug`). |
