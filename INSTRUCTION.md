# PROJECT: WALLPAPER AI
## Build a Complete Local AI Wallpaper Generation System for Windows 10/11

> Исходное техническое задание (сохранено без изменений). Рабочие материалы и отчёты — в `docs/`.

### YOUR ROLE

You are a senior C++ developer, Rust developer, Windows systems engineer, and UI/UX designer.

Your task is to build a complete, production-quality Windows application that generates AI wallpapers locally using Stable Diffusion.

**Do not create a prototype, mock application, or UI-only demonstration. Build a real, working application.**

You are responsible for:

1. Downloading the official source code.
2. Compiling the C++ inference engine.
3. Developing the Rust backend.
4. Developing the Rust graphical client.
5. Implementing Windows Service integration.
6. Implementing communication between the client and backend.
7. Implementing local image generation.
8. Implementing automatic wallpaper management.
9. Implementing scheduled image generation.
10. Testing and building the complete application.

Do not stop after creating the project structure.

Continue until the application can generate an image, display it, and apply it as the Windows desktop wallpaper.

---

# 1. PROJECT OVERVIEW

Project name:

**Wallpaper AI**

Target operating systems:

- Windows 10 x64
- Windows 11 x64

Programming languages:

- Rust: GUI, backend, Windows services, scheduling, configuration.
- C++: Stable Diffusion inference engine.
- Optional shaders or platform-specific code when necessary.

The application must work entirely offline after the required models and dependencies have been downloaded.

Do not use:

- Cloud AI inference APIs.
- Online image generation services.
- Python as a runtime dependency.
- Electron.
- Chromium-based application frameworks.
- External servers for inference.

Use native Windows integration.

## Main architecture

```text
                   WINDOWS 10 / 11
                          |
             +------------+------------+
             |                         |
             v                         v
      WALLPAPER AI GUI           WINDOWS SERVICE
          (Rust)                    (Rust)
             |                         |
             |                         |
      System Tray                Background Worker
      Main Window                Task Scheduler
      Image Preview              Model Manager
      Prompt Editor              Configuration
      Settings                   Generation Queue
      History                    Wallpaper Manager
             |                         |
             +------------+------------+
                          |
                          v
                  LOCAL IPC LAYER
                  Named Pipes / API
                          |
                          v
                  INFERENCE MANAGER
                        (Rust)
                          |
                          v
                 STABLE-DIFFUSION.CPP
                        (C++)
                          |
             +------------+------------+
             |            |            |
             v            v            v
            CPU          CUDA        VULKAN
             |            |            |
             +------------+------------+
                          |
                          v
                    GGUF MODEL
                          |
                          v
                   IMAGE GENERATION
                          |
                          v
                     PNG / JPG
                          |
                          v
                  WINDOWS WALLPAPER
```

The GUI must not directly manage inference processes.

The backend must own all generation jobs and configuration.

Closing or crashing the GUI must not terminate the backend or interrupt active generation.

---

# 2. DOWNLOAD AND BUILD STABLE-DIFFUSION.CPP

Official repository:

https://github.com/leejet/stable-diffusion.cpp

Clone the repository:

```powershell
git clone --recursive https://github.com/leejet/stable-diffusion.cpp
```

Read the official README and build instructions.

Inspect:

- CMake configuration.
- Available CPU backends.
- CUDA backend.
- Vulkan backend.
- Supported model formats.
- Available C/C++ interfaces.
- Image generation parameters.
- Device selection.
- Memory management.
- Model loading and unloading.

Do not assume that all backend options or model architectures are supported.

Verify the actual capabilities of the checked-out version.

## Build requirements

Create separate build configurations:

```text
build/
    cpu/
    cuda/
    vulkan/
```

### CPU build

Must support CPU-only image generation.

Use appropriate optimizations for the detected processor.

### CUDA build

Support compatible NVIDIA GPUs.

Detect available CUDA devices.

Allow users to select a GPU.

### Vulkan build

Support compatible Vulkan devices.

Enumerate Vulkan-capable GPUs.

Allow users to select the device.

If the upstream inference engine does not support a requested feature, investigate the implementation and document the limitation.

Do not pretend that an unsupported backend works.

### C++ integration

Prefer a stable C ABI wrapper around the inference engine.

The Rust backend should communicate with the C++ engine through a carefully designed FFI interface.

If direct FFI is unsafe or impractical, use a separate inference worker process with IPC.

The worker-process approach is preferred when it provides better crash isolation.

The interface should support:

```cpp
engine_initialize()
engine_list_devices()
engine_load_model()
engine_unload_model()
engine_generate()
engine_cancel()
engine_get_progress()
engine_get_status()
engine_shutdown()
```

These are proposed wrapper operations, not assumed existing upstream functions.

Implement them using the actual available engine interfaces.

Avoid duplicating the inference engine.

---

# 3. RUST TECHNOLOGY STACK

Recommended components:

| Component | Technology |
|---|---|
| GUI | Slint |
| Backend | Rust |
| Async runtime | Tokio |
| IPC | Windows Named Pipes |
| Configuration | Serde |
| Persistent storage | SQLite |
| Windows integration | windows-rs |
| Image processing | image |
| Logging | tracing |
| C++ integration | C ABI / FFI |
| Build system | Cargo + CMake |

Official Slint repository:

https://github.com/slint-ui/slint

Official Rust Windows bindings:

https://github.com/microsoft/windows-rs

The GUI must be native, lightweight, responsive, and visually polished.

Avoid heavy web-based frameworks.

---

# 4. WINDOWS SERVICE ARCHITECTURE

Implement a real Windows Service.

Service name:

```text
WallpaperAIService
```

Display name:

```text
Wallpaper AI Background Service
```

Startup mode:

```text
Automatic (Delayed Start)
```

The service must:

- Start automatically with Windows.
- Run independently of the GUI.
- Manage scheduled jobs.
- Store configuration.
- Maintain generation history.
- Start and stop inference workers.
- Recover from worker crashes.
- Support controlled shutdown.
- Write diagnostic logs.

Important:

Windows services run in Session 0.

Do not attempt to display the graphical interface directly from the service.

The GUI must run in the interactive user session.

Use the service for background operations and a per-user agent for operations that require the logged-in user's desktop.

## Per-user agent

Implement:

```text
WallpaperAIUserAgent.exe
```

Responsibilities:

- Apply desktop wallpapers.
- Handle user-session events.
- Communicate with the service.
- Synchronize user preferences.
- Manage session-specific tasks.

The agent should start automatically when the user logs in.

Use a supported Windows per-user startup mechanism, such as a scheduled task or an appropriate startup registration.

The background service itself must use the Windows Service Control Manager.

## Service recovery

Configure Windows Service Recovery:

```text
First failure: Restart service
Second failure: Restart service
Subsequent failures: Restart service
```

Implement appropriate restart delays and crash-loop protection.

---

# 5. LOCAL IPC COMMUNICATION

All components must communicate locally.

Preferred transport:

**Windows Named Pipes**

Example:

```text
\\.\pipe\WallpaperAI
```

The IPC protocol must support:

```text
GET_STATUS
GET_MODELS
GET_DEVICES
GET_SETTINGS
UPDATE_SETTINGS

GENERATE_IMAGE
CANCEL_GENERATION
GET_GENERATION_PROGRESS

GET_HISTORY
GET_SCHEDULES
CREATE_SCHEDULE
UPDATE_SCHEDULE
DELETE_SCHEDULE

APPLY_WALLPAPER
RESTART_WORKER
GET_LOGS
```

Use structured request and response messages.

JSON is acceptable for the control protocol.

Use length-prefixed framing and validate message sizes.

For large images, return a secure local file reference or use a dedicated binary transfer mechanism rather than embedding image data into JSON.

## Security

The application must not expose a public network endpoint by default.

Named Pipes must have appropriate Windows access control lists.

Only authorized local users should be able to access their jobs and settings.

The service must validate every command.

Do not allow arbitrary command execution through IPC.

If an HTTP API is implemented, it must be optional and disabled by default.

When enabled, bind it only to:

```text
127.0.0.1
```

Use authentication or another suitable local authorization mechanism for sensitive operations.

---

# 6. GRAPHICAL INTERFACE

Create a beautiful desktop application using Rust and Slint.

The interface should look like a modern Windows 11 application.

Design requirements:

- Dark theme by default.
- Rounded corners.
- Smooth animations.
- Modern icons.
- Responsive layout.
- Clean typography.
- Minimal visual clutter.
- GPU-efficient rendering.
- High-DPI support.
- Windows 10 compatibility.

Suggested visual style:

```text
Background: #101116
Sidebar:    #181A21
Cards:      #222530
Accent:     #8B7CFF
Text:       #F5F5F7
```

These are design suggestions, not mandatory exact values.

## Main window layout

```text
+---------------------------------------------------------------+
| Wallpaper AI                                      _  []  X    |
+------------------+--------------------------------------------+
|                  |                                            |
|  WALLPAPER AI    |              IMAGE PREVIEW                 |
|                  |                                            |
|  [Generate]      |                                            |
|                  |                                            |
|  [Schedule]      |                                            |
|                  |                                            |
|  [History]       |                                            |
|                  |                                            |
|  [Settings]      |                                            |
|                  |                                            |
|                  |                                            |
|                  |                                            |
|                  +--------------------------------------------+
|                  |                                            |
|                  |  Describe your wallpaper...                |
|                  |                                            |
|                  |  [Prompt input........................]    |
|                  |                                            |
|                  |  [Generate] [Apply Wallpaper]               |
|                  |                                            |
+------------------+--------------------------------------------+
| Service: Running | Model: Loaded | Device: CUDA | Ready        |
+---------------------------------------------------------------+
```

The layout must be functional, not merely decorative.

---

# 7. GENERATION PAGE

The first sidebar item is:

**Generate**

The main page contains three major areas.

## Center: Image preview

Display the generated image.

Before generation, display an attractive placeholder.

During generation, show:

- Current generation status.
- Progress percentage when available.
- Elapsed time.
- Selected model.
- Selected device.
- Estimated remaining time when a reliable estimate exists.

Do not invent progress percentages.

If the inference engine cannot provide reliable progress, show an indeterminate progress indicator.

After generation, display the image.

Allow the user to:

- Apply as wallpaper.
- Save image.
- Open image folder.
- Regenerate.
- Copy image.
- View generation details.

## Bottom: Prompt editor

The prompt editor must be located below the image preview.

Include:

```text
Prompt:
[ A futuristic city at night with neon lights... ]

Negative prompt:
[ blurry, distorted, low quality... ]

[Generate Image]
```

Advanced options should be collapsible.

Support:

- Width.
- Height.
- Steps.
- CFG scale.
- Seed.
- Sampling method.
- Model selection.
- Device selection.

Show only options supported by the selected model and inference backend.

## Generate button

When clicked:

1. Validate the prompt.
2. Send a generation request to the backend.
3. Add the request to the generation queue.
4. Start the inference worker.
5. Receive progress updates.
6. Display the resulting image.
7. Save generation metadata.
8. Allow the user to apply the wallpaper.

The GUI must remain responsive throughout generation.

---

# 8. SCHEDULE PAGE

The second sidebar item is:

**Schedule**

This is one of the most important features.

The user must be able to schedule wallpaper generation.

Support the following scheduling modes.

### Mode A: Specific date and time

Example:

```text
Date: 2026-12-25
Time: 18:00

Prompt:
Christmas village with snow and warm lights
```

At the selected time, generate the image.

### Mode B: Daily schedule

Example:

```text
Every day at 07:00
Generate a new wallpaper.
```

### Mode C: Weekly schedule

Example:

```text
Every Sunday at 10:00
Generate a new wallpaper.
```

### Mode D: Seasonal wallpapers

Provide built-in seasonal presets:

- Spring
- Summer
- Autumn
- Winter

Example:

```text
Season: Winter

Prompt:
Beautiful snowy mountain landscape,
cinematic lighting, realistic photography
```

The scheduler should determine the current season using configurable hemisphere and calendar rules.

Allow the user to override automatic season selection.

### Mode E: Random wallpaper generation

Add:

```text
Random Generation
```

The backend selects a prompt from a user-configurable collection.

Example categories:

- Nature.
- Mountains.
- Cities.
- Cars.
- Cyberpunk.
- Space.
- Minimalism.
- Anime.
- Abstract.

Generate a wallpaper at the configured interval.

### Mode F: Quiet scheduled generation

This mode is designed for low-priority background work.

Example:

```text
Quiet Generation: Enabled

CPU Threads: 1
Priority: Low
Memory Budget: 2048 MB
```

The scheduler should generate images while minimizing disruption to the user.

Important:

A memory budget is a target, not a guarantee.

The engine must estimate model memory requirements and refuse incompatible configurations instead of causing uncontrolled memory exhaustion.

---

# 9. SETTINGS PAGE

The third major page is:

**Settings**

All persistent settings must be stored and managed by the backend.

The GUI is only a client.

## Section A: Model selection

Display all available compatible models.

Example:

```text
MODEL SELECTION

[▼ Select Model]

Models:
- Model A.gguf
- Model B.gguf
- Model C.gguf
```

Allow users to:

- Import a model.
- Select a model.
- Remove a model from the application library.
- View model metadata.
- View model compatibility.
- Choose a default model.

Prefer GGUF models.

However, do not assume every GGUF file is a valid Stable Diffusion model.

Validate architecture, tensor compatibility, required companion files, and support in the selected inference engine.

Some models may require additional VAE, text encoder, or other files.

Provide understandable error messages when dependencies are missing.

## Section B: Generation backend

Provide:

```text
GENERATION DEVICE

( ) CPU
( ) CUDA
( ) Vulkan
```

CPU mode:

- CPU thread count.
- Low-priority mode.
- Memory-saving options when supported.

CUDA mode:

- GPU selection.
- Device information.
- Available memory.
- Supported inference options.

Vulkan mode:

- Vulkan device selection.
- Device information.
- Available memory when detectable.
- Supported inference options.

Do not include OpenGL.

## Section C: GPU selection

Example:

```text
AVAILABLE DEVICES

[ ] NVIDIA GeForce RTX 4060
[ ] NVIDIA Tesla P100
[ ] Intel Integrated Graphics
```

This list is illustrative.

Enumerate real hardware dynamically.

Do not hardcode GPU names.

Display which backend supports each device.

If a GPU cannot run the selected model, explain why.

Allow only valid device selections.

## Section D: Quiet generation

Provide:

```text
QUIET GENERATION

[ ] Enable quiet mode

CPU threads:       [1]
Process priority:  [Low]
Memory limit:      [2048 MB]
```

Quiet mode must:

- Reduce CPU usage.
- Limit the number of CPU threads.
- Use low process priority.
- Avoid aggressive GPU utilization when possible.
- Respect configurable memory targets.
- Pause or postpone scheduled work when system resources are insufficient.

Do not claim that one CPU thread guarantees low memory usage.
Model size and inference buffers still determine memory requirements.

## Section E: Background service

Display:

```text
SERVICE STATUS

Status: Running
Uptime: 03:42:15
Active jobs: 1
Queue: 2

[Restart Worker]
[Reconnect]
[View Logs]
```

The user must be able to reconnect after the GUI crashes.
Provide safe service-management actions with appropriate permissions.
Do not restart the entire Windows Service unnecessarily.
Prefer restarting an isolated inference worker.

---

# 10. SYSTEM TRAY

The application must support the Windows notification area.

When the user closes the main window:

```text
Window closes
       |
       v
Application remains in system tray
```

Provide a setting to choose whether closing the window minimizes to tray or exits the GUI.
The Windows Service must remain active in either case.

Tray menu:

```text
Wallpaper AI
-------------------------
Open Wallpaper AI
Generate Wallpaper
Apply Last Wallpaper
Pause Scheduled Generation
-------------------------
Service Status: Running
-------------------------
Exit GUI
```

Double-clicking the tray icon should open the main window.

Use native Windows tray integration.
The tray process should be lightweight.

---

# 11. WALLPAPER MANAGEMENT

Implement actual Windows desktop wallpaper integration.

Use supported Windows APIs.

The application must be able to:

- Apply a generated image as wallpaper.
- Restore the previous wallpaper.
- Save wallpaper history.
- Select wallpaper fit mode.
- Handle multiple monitors.
- Apply different wallpapers to different monitors.

Prefer the Windows `IDesktopWallpaper` API where supported.

The per-user agent must perform wallpaper operations in the correct interactive session.

Do not perform interactive desktop operations from Session 0.

---

# 12. IMAGE GENERATION HISTORY

Implement persistent history.

Store:

```text
Generation ID
Prompt
Negative prompt
Model
Backend
Device
Seed
Resolution
Steps
Creation time
Image path
Generation duration
Status
```

Use SQLite for metadata.

Store image files separately.

Allow the user to:

- Browse history.
- Search prompts.
- Reuse previous settings.
- Apply old wallpapers.
- Delete generated images.
- Export images.

The history must survive GUI and service restarts.

---

# 13. CONFIGURATION STORAGE

Store persistent configuration in the backend.

Use appropriate Windows directories.

For example:

```text
%ProgramData%\WallpaperAI\
```

For machine-wide service data.

And:

```text
%LocalAppData%\WallpaperAI\
```

For per-user configuration and history.

Do not store sensitive user data in unrestricted machine-wide directories.

Separate user-specific settings and files from service-wide settings.

Use atomic configuration updates.

---

# 14. GENERATION QUEUE

Implement a persistent job queue.

Example:

```text
Job 1: Running
Job 2: Waiting
Job 3: Scheduled
Job 4: Completed
```

Support:

- Add job.
- Cancel job.
- Retry job.
- Pause scheduling.
- Resume scheduling.
- Set priority.
- Query progress.

Only run as many concurrent inference jobs as the hardware can safely support.

Default to one active generation worker.

If the GUI crashes, the current generation must continue.

If the worker crashes, mark the job appropriately and attempt controlled recovery.

Do not silently lose queued jobs.

---

# 15. SMART RESOURCE MANAGEMENT

Implement resource monitoring.

Monitor:

- CPU usage.
- Available RAM.
- GPU availability.
- Available VRAM when supported.
- Current inference activity.

Add an optional feature:

**Generate When Idle**

Example:

```text
Generate wallpaper when:

CPU usage is below 20%
System is idle for 10 minutes
Sufficient RAM is available
```

Make thresholds configurable.

This feature must be optional.

Use reliable Windows APIs for idle detection.

Do not interrupt foreground applications unnecessarily.

---

# 16. WEATHER PAGE — PLACEHOLDER

Add a section called:

**Weather**

For now, display:

```text
Weather Wallpapers

Coming Soon

Automatically generate wallpapers
based on current weather conditions.

[Feature unavailable]
```

Do not implement an online weather service yet.

The placeholder should match the visual style of the application.

Future architecture should allow a weather provider to be added without redesigning the entire backend.

---

# 17. ADDITIONAL FEATURES

Implement the following useful features where practical.

## Feature A: Prompt presets

Allow the user to save favorite prompts.

Example:

```text
Preset: Cyberpunk City

Prompt:
A futuristic cyberpunk city at night,
neon reflections, cinematic lighting
```

## Feature B: Automatic screen resolution

Detect monitor resolution.
Offer to generate images matching the desktop aspect ratio.

Warn if the selected resolution may exceed available memory.

## Feature C: Automatic wallpaper rotation

Allow rotation between previously generated images without running inference.

Example:

```text
Change wallpaper every 30 minutes.
```

## Feature D: Battery-aware scheduling

For laptops:

Pause expensive background generation when running on battery.
Make this behavior configurable.

## Feature E: Crash recovery

If the inference worker crashes:

1. Detect failure.
2. Preserve diagnostic logs.
3. Mark the active job as interrupted.
4. Restart the worker when safe.
5. Offer to retry the job.

## Feature F: Generation notifications

Show Windows notifications when a scheduled wallpaper finishes.
Allow notifications to be disabled.

## Feature G: First-run setup

Create a simple setup wizard:

```text
Welcome to Wallpaper AI

1. Select model folder
2. Import compatible model
3. Select CPU / CUDA / Vulkan
4. Test generation
5. Configure background service
6. Finish
```

Do not force the user to configure advanced settings before using the application.

---

# 18. PROJECT STRUCTURE

Use a clean modular architecture.

Suggested structure:

```text
WallpaperAI/
│
├── README.md
├── Cargo.toml
├── CMakeLists.txt
│
├── crates/
│   │
│   ├── wallpaper-gui/
│   │   ├── src/
│   │   └── ui/
│   │
│   ├── wallpaper-service/
│   │   └── src/
│   │
│   ├── wallpaper-agent/
│   │   └── src/
│   │
│   ├── wallpaper-core/
│   │   └── src/
│   │
│   ├── wallpaper-ipc/
│   │   └── src/
│   │
│   ├── wallpaper-scheduler/
│   │   └── src/
│   │
│   └── wallpaper-inference/
│       └── src/
│
├── inference/
│   ├── stable-diffusion.cpp/
│   └── wrapper/
│
├── assets/
│   ├── icons/
│   └── themes/
│
├── installer/
│
├── scripts/
│   ├── build.ps1
│   ├── install-service.ps1
│   └── uninstall-service.ps1
│
├── tests/
│
└── docs/
    ├── ARCHITECTURE.md
    ├── BUILD.md
    ├── IPC_PROTOCOL.md
    ├── SERVICE.md
    └── MODEL_SUPPORT.md
```

You may improve the structure if necessary.

Avoid unnecessary complexity.

---

# 19. BUILD AND INSTALLATION

Create a PowerShell build script.

Example:

```powershell
.\scripts\build.ps1
```

The script should:

1. Verify required build tools.
2. Check Rust installation.
3. Check CMake.
4. Check C++ compiler.
5. Detect available inference backends.
6. Build the C++ engine.
7. Build the Rust backend.
8. Build the Rust GUI.
9. Run tests.
10. Package the application.

Provide options for CPU, CUDA, and Vulkan builds.

Do not require CUDA to build the CPU-only application.

## Installer

Create a Windows installer.

The installer must:

- Install application binaries.
- Register the Windows Service.
- Configure service recovery.
- Register the per-user agent startup.
- Create required directories.
- Set appropriate permissions.
- Provide an uninstaller.

Do not automatically download large models without user consent.

Do not automatically start expensive generation jobs during installation.

---

# 20. TESTING REQUIREMENTS

Test the following scenarios.

### Test 1: CPU generation

Load a compatible model.

Generate a real image using CPU inference.

### Test 2: CUDA generation

If CUDA hardware is available, test actual GPU inference.

### Test 3: Vulkan generation

If Vulkan hardware is available, test actual Vulkan inference.

### Test 4: GUI crash

Start generation.

Terminate the GUI.

Verify that generation continues in the backend.
Restart the GUI.
Verify that it reconnects and displays the correct job status.

### Test 5: Worker crash

Terminate the inference worker.
Verify that the service remains running.
Verify that the worker can be restarted.

### Test 6: Scheduled generation

Create a schedule.
Verify that the job starts at the correct time.

### Test 7: Wallpaper application

Generate an image.
Apply it as desktop wallpaper.
Verify the result.

### Test 8: Windows startup

Restart Windows in an appropriate test environment.
Verify that the service starts automatically and the per-user agent starts after login.

### Test 9: Quiet mode

Configure:

```text
CPU threads: 1
Priority: Low
```

Verify the actual inference worker settings.
Measure memory usage.

### Test 10: Offline operation

Disconnect the network.
Verify that imported models can generate images without internet access.

Do not mark a test as passed without actually executing it.
If the test environment lacks required hardware, mark the test as NOT TESTED and explain why.

---

# 21. DEVELOPMENT ORDER

Follow this exact development sequence.

## PHASE 1 — RESEARCH

Inspect the official stable-diffusion.cpp repository.

Determine:

- Supported models.
- Available build backends.
- Available APIs.
- Windows build requirements.
- Device-selection capabilities.

Write the findings to:

```text
docs/RESEARCH.md
```

## PHASE 2 — C++ INFERENCE

Compile the engine.

Test image generation independently of Rust.

Verify that a real image is produced.

## PHASE 3 — RUST BACKEND

Implement:

- Configuration.
- Model management.
- Inference integration.
- Job queue.
- IPC.
- Persistent storage.

Test the backend without the GUI.

## PHASE 4 — WINDOWS SERVICE

Implement the Windows Service.

Verify startup, shutdown, recovery, and worker management.

## PHASE 5 — GRAPHICAL CLIENT

Implement the Slint GUI.

Build the main layout.
Connect all controls to real backend operations.

## PHASE 6 — SCHEDULER

Implement scheduled generation and seasonal presets.

## PHASE 7 — WALLPAPER INTEGRATION

Implement wallpaper application through the per-user agent.

## PHASE 8 — PACKAGING

Create a Windows installer.

## PHASE 9 — TESTING

Execute integration tests.
Fix identified bugs.

---

# 22. IMPORTANT DEVELOPMENT RULES

Follow these rules strictly.

1. Do not generate fake inference results.
2. Do not simulate successful generation.
3. Do not use placeholder functionality for core features.
4. Do not replace the C++ inference engine with Python.
5. Do not use cloud APIs.
6. Do not make the GUI responsible for background jobs.
7. Do not terminate inference when the GUI closes.
8. Do not hardcode available GPU devices.
9. Do not assume arbitrary GGUF files are compatible.
10. Do not claim unsupported backends work.
11. Do not use OpenGL inference.
12. Do not expose the service to the internet.
13. Do not require the user to keep the GUI open.
14. Do not silently swallow errors.
15. Do not leave core buttons disconnected.
16. Do not claim tests passed without evidence.
17. Do not install the service or modify Windows startup settings without explicit user approval.

If a technical limitation exists, investigate it and implement the best practical solution.

Document any unavoidable limitations.

---

# 23. FINAL DELIVERABLES

At completion, provide:

```text
WallpaperAI.exe
WallpaperAIService.exe
WallpaperAIUserAgent.exe
WallpaperAIInferenceWorker.exe
WallpaperAI-Setup.exe
```

Executable names may be adjusted to match the final architecture.

Provide:

- Complete Rust source code.
- Complete C++ integration source code.
- Build scripts.
- Installer configuration.
- User documentation.
- Developer documentation.
- Test results.
- Known limitations.

The final application must allow the user to:

1. Launch the GUI from the system tray.
2. Enter an image prompt.
3. Select a compatible model.
4. Select CPU, CUDA, or Vulkan.
5. Generate an actual image.
6. Preview the generated image.
7. Apply it as wallpaper.
8. Schedule future generations.
9. Close the GUI while background jobs continue.
10. Reopen the GUI and reconnect to the service.

---

# 24. FINAL INSTRUCTION

Start implementing the project now.

Do not stop at planning or architecture diagrams.

Begin by inspecting the official stable-diffusion.cpp repository.

Then compile the inference engine and verify image generation.

Continue through the Rust backend, Windows Service, graphical interface, scheduler, wallpaper integration, and installer.

Keep the project buildable after each phase.

At the end of each phase, report:

- What was implemented.
- Which files were created or modified.
- What was compiled.
- Which tests passed.
- What remains incomplete.

Do not invent successful results.

The ultimate objective is a real, polished, fully local AI wallpaper generation application for Windows 10 and Windows 11.
