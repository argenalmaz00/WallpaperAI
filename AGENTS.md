# AGENTS.md

Wallpaper AI — Windows 10/11 x64 local wallpaper generator: Rust workspace (service, GUI host, tray agent, worker, CLI, shared crates), a static Tauri 2/WebView2 UI, C++ `stable-diffusion.cpp` engines, and an Inno Setup installer. Everything runs locally; no cloud services.

## Repository layout

- `crates/wallpaper-core` — shared serde types, settings validation, SQLite (`src/db.rs`), paths, metrics.
- `crates/wallpaper-ipc` — request/response protocol (`src/protocol.rs`), named-pipe transport, diagnostic CLI example (`examples/wai-cli.rs`).
- `crates/wallpaper-inference` — inference worker and `libloading` FFI to `engines\<backend>\stable-diffusion.dll`.
- `crates/wallpaper-scheduler` — next-run calculation, prompt selection, `RunConditions` / `evaluate_conditions`.
- `crates/wallpaper-service` — `WallpaperAIService.exe` (`--console` for foreground), job runner/queue, scheduler and idle loops, worker supervisor, update-install guard, IPC server (`src/server.rs`). All business logic lives here.
- `crates/wallpaper-gui` — thin Tauri 2 host (`src/main.rs`); updater in `src/update.rs`. UI is plain HTML/CSS/ES modules in `webui/` (no Node/npm/bundler), embedded into the exe by Tauri `custom-protocol`.
- `crates/wallpaper-agent` — per-session tray icon, autostart, wallpaper/lock-screen application, toasts, user presence.
- `installer/WallpaperAI.iss` — Inno Setup installer script.
- `scripts/` — build, engine, signing, install/uninstall scripts and `check-themes.mjs`.
- `tests/smoke.ps1` — release smoke test (needs staged engine/model).
- `docs/` — `ARCHITECTURE.md` is the design reference; `README.md` is the Russian user landing page; `BUILD.md`, `SIGNING.md`, `IPC_PROTOCOL.md`, `MODEL_SUPPORT.md`, `LIMITATIONS.md`, `TESTING.md` (test counts/SDK notes there may lag; trust `cargo test`).
- `inference/` — pinned upstream `stable-diffusion.cpp` checkout (git-ignored, has its own `.git`). Do not modify unless the task explicitly targets the C++ engine.

## Commands

Run from the repository root in PowerShell. Use `-j 1` / `$env:CARGO_BUILD_JOBS='1'` on low-memory machines: parallel rustc/LTO links get killed.

```powershell
cargo test --workspace -j 1                       # full test suite
cargo test -p wallpaper-core                      # single crate
cargo test -p wallpaper-service --bin WallpaperAIService
cargo test -p wallpaper-gui --bin WallpaperAI
node --check crates\wallpaper-gui\webui\js\pages\schedules.js
node scripts\check-themes.mjs                     # themes/previews/contrast/parity check
```

Release build (reuses staged `engines/<backend>/`; builds Rust, stages `dist\WallpaperAI`, compiles and signs installer):

```powershell
$env:CARGO_BUILD_JOBS='1'
& .\scripts\build.ps1 -Backends cpu,cuda,vulkan -SkipEngine -SkipTests
```

- Invoke `build.ps1` directly in PowerShell as above; passing a comma list through `powershell -File ... -Backends cpu,cuda,vulkan` is parsed as one string and fails validation.
- Full engine rebuild is separate and slow (MSVC/CMake/Ninja required): `.\scripts\build_engine.ps1 -Backends cpu,cuda,vulkan -Jobs 2`.
- Verify signatures: `.\scripts\sign.ps1 -VerifyOnly -Dist` and `.\scripts\sign.ps1 -VerifyOnly -Installer`. Local self-signed cert `CN=Wallpaper AI` is used here; never commit certificates/private keys. The scripts also honor `WALLPAPERAI_SIGN_THUMBPRINT` / `WALLPAPERAI_SIGN_PFX`.
- There is no JS unit-test runner and no npm/package.json. Verify WebUI changes with `node --check`, `scripts/check-themes.mjs`, `scripts/check-min-window.mjs`, and a throwaway Playwright mock harness kept outside the repo (never commit mock servers, logs, or test artifacts).

## Conventions and gotchas

- **Do not touch** `uploads/` (not git-ignored, may contain user data), build/log artifacts (`target/`, `build/`, `dist/`, `engines/`, `models/`, `*.log`), or `inference/`. Stage only intended tracked files/new source files.
- **Frontend has no build step.** `webui/index.html` loads ES modules directly; CSP allows only self scripts. UI calls the service through the single Tauri command `ipc(request, timeout)` wrapped in `js/api.js`. Add protocol variants in `wallpaper-ipc/src/protocol.rs` and dispatch in `wallpaper-service/src/server.rs`.
- **Translations:** every UI string is registered in per-module EN/RU bundles (e.g. `schedules.js`, `settings.js`, `studio.js`, `activity.js`) plus shared keys in `js/i18n.js`. Keep EN/RU keys in parity. Read/write these UTF-8 files with the read/edit/write tools or Node scripts — PowerShell console/here-strings can mangle Cyrillic.
- **Persistence compatibility:** new persisted fields need `#[serde(default)]`. SQLite in `core/src/db.rs` uses plain `CREATE TABLE IF NOT EXISTS` plus defensive normalization on read (for example legacy `random` schedules), not numbered migrations. Recently added transient job fields are intentionally not stored.
- **Themes:** palettes/tokens live in `webui/styles/tokens.css`; a theme also needs entries in `settings.js` (`THEMES`, previews, EN/RU names), `actions.js` apply/resolve logic, and `core/src/settings.rs` validation. Run `node scripts/check-themes.mjs`.
- **Scheduling semantics:** automatic schedules are gated in `wallpaper-service/src/loops.rs` (`tick_schedules`) using `wallpaper-scheduler::evaluate_conditions`. Manual "Run now" sets `GenerationParams.manual = true` and must bypass automatic wait conditions preemption/battery gating, while real feasibility errors (missing model, memory) still fail. `idle` schedules stay enabled with a 30-minute cooldown; failed conditions defer indefinitely.
- **Background job override:** `CONTINUE_JOB` sets `resume_override`; it bypasses only non-resource waits (`user-active`, `scheduler-paused`, `battery`). CPU/GPU pressure (`external-cpu`, `external-gpu`) and RAM limits still pause/refuse, including soft/critical RAM checks when continuing.
- **Update safety:** GitHub updater is user-initiated (`check` → `download` → `install`). `update_guard.rs` / `state.update_install_guard` must block installation while any job is active/queued/paused or an enabled schedule is due/within 10 minutes, and while the install lock is held. Downloads remain allowed during generation.
- **GPU/backend rules:** effective CPU backend clears/disables GPU schedule fields; explicit schedule GPU limits fail closed when readings are unavailable. Keep both backend and UI behavior in sync.
- **Scheduler time:** uses local wall-clock times and DST-aware `Local` conversions; `RunScheduleNow` goes through `fire_schedule_manual` and keeps schedule metadata without setting schedule state.

## Releases and versioning

- On code changes bump all three: workspace `version` in `Cargo.toml`, the 7 `wallpaper-*` entries in `Cargo.lock`, and `installer/WallpaperAI.iss` (`MyAppVersion "<x.y.z>"`, `VersionInfoVersion=<x.y.z>.0`). Current line is 2.12.0; next minor is 2.13.0.
- Release workflow: run tests/UI checks, signed build, verify signatures/versions, commit, push `main`, tag `v<version>`, publish GitHub Release on `argenalmaz00/WallpaperAI` with asset named exactly `WallpaperAI-Setup.exe` (the in-app updater ranks that filename first and only reads stable, non-draft releases with numeric tags). Do not publish releases unless the user asks.

## Known limitations

- **Windows only**: Windows 10/11 x64; there is no Linux or macOS build.
- **User-supplied models**: Wallpaper AI does not bundle or auto-download model weights. Compatibility depends on the pinned `stable-diffusion.cpp` engine; single-file SD 1.x GGUF models are the best-tested path, and some checkpoints may be reported as unsupported.
- **Slow CPU generation**: CPU works everywhere, but practical generation times require a Vulkan or CUDA GPU. Model and activation buffers must fit in available RAM/VRAM.
- **GPU backends**: Vulkan needs a Vulkan-capable driver. The CUDA engine is built and shipped, but real CUDA kernel execution could not be tested on the maintainer's virtualized build machine (CUDA driver failed to initialize); only the probe-and-fallback path (Vulkan -> CPU) was verified there. Explicit `Vulkan`/`CUDA` selection fails when the engine or device is missing instead of falling back; `Auto` probes devices in the signed-in user session and records the backend that actually ran.
- **Interactive session required for GPU**: with no signed-in desktop user, GPU jobs fail with a clear message instead of silently running on CPU.
- **Weather not implemented**: the Weather page is a "coming soon" placeholder with no forecast or weather-scene features.
- **Localization scope**: app UI is English/Russian (`Auto` follows the Windows display language); tray menus, native toasts, logs, CLI and installer are English/system.
- **History handoff**: "Use parameters in Studio" restores prompt, negative prompt, model, size, steps, CFG, seed, sampler and backend, but not per-generation VAE, LoRA or scheduler selections.
- **Updates**: user-initiated only; sees published, stable (non-draft, non-prerelease) GitHub Releases with a numeric tag and an attached `WallpaperAI-Setup.exe`.
- **No cloud or remote access**: no account, sync or remote queue; the optional HTTP API is disabled in this build.
