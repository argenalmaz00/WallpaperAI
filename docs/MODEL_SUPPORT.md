# Model support

Wallpaper AI does **not** bundle or download models. Models are user-supplied
files. The application never downloads anything from the internet; after a
model is on disk, generation works fully offline.

## Accepted file types

The import dialog and `ImportModel` accept files with these extensions:

- `.gguf` — recommended (quantized weights, one file),
- `.safetensors`,
- `.ckpt`.

The extension check is only a gate. The actual compatibility test is loading
the file through the inference engine (`ProbeModel` / "Validate" in Settings):
the worker calls the engine's model loader with the selected backend and
reports `ok` / `unsupported` / `missing` plus the engine's error message. A
file that the engine cannot load is marked `unsupported` and cannot be used for
generation until removed or replaced.

Not every file with the right extension is compatible: the model family must
be supported by the pinned `stable-diffusion.cpp` revision, and auxiliary
files required by a family (for example a separate VAE or text encoder for some
architectures) must also be supplied/configured. Single-file SD 1.x GGUF files
are the best-tested path.

## Import flow

1. The GUI (or `wai-cli import-model <path>`) sends `ImportModel { path }`.
2. The service validates the path and extension. If the file is outside the
   models directory it is copied into `%ProgramData%\WallpaperAI\models\`
   (buffered copy; disk space and copy errors are reported).
3. A `ModelRecord` is inserted/updated in SQLite with size, file name, status
   (`pending`/`ready`/`unsupported`/`missing`), message and default flag.
4. The first imported model (or an explicitly selected one) becomes the default
   used by the Generate page and scheduler.
5. `ProbeModel` runs the engine probe; the result updates the record status and
   message. Generation itself also reports model-load errors honestly (the job
   fails with the engine message; no fake output is produced).

Imported files are copied only, never moved; the original remains where the
user selected it. Removing a model deletes the library's copy and its record;
it never touches the user's original file outside the models directory.

## Model settings

- Default model: chosen in Settings or on first run ("Use" / Import). Stored in
  `settings.default_model_id`.
- Optional VAE path: `settings.vae_path` is the global fallback, passed to the
  engine (`vae_path` option) when non-empty; when empty the model's built-in
  VAE is used. Studio's VAE section can pick a per-generation VAE file, clear
  it to fall back to Settings/built-in, or explicitly force the built-in VAE;
  the same override is available per schedule (`ScheduleParams.vae_path`).
  An empty path is never sent to the engine as an override.
- VAE decode mode: `params.vae_decode` is `auto` (default), `tiled` or `full`.
  `auto` tiles quiet jobs and outputs above 1 megapixel, `tiled` always uses
  tiled VAE decode, and `full` prefers full-frame decode for non-quiet jobs
  while quiet mode still tiles to keep peak memory safe.
- Default prompt / negative prompt, size, steps, CFG, seed and sampler are
  stored in settings and used as defaults for the Generate page and schedules.
- Per-schedule overrides (prompt, negative prompt, width, height, steps, VAE)
  take precedence over global defaults; empty fields fall back to settings.

## Verified model in this repository

| Field | Value |
| --- | --- |
| File | `models\stable-diffusion-v1-5-Q4_0.gguf` |
| Size | 1,566,768,416 bytes (~1.46 GiB) |
| Family | Stable Diffusion 1.5, GGUF Q4_0 |
| Format check | Accepted |
| Probe/generation | Verified with the CPU engine (see `docs\TEST_RESULTS.md`) |

No other model was downloaded or verified here. The UI, scheduler, history and
IPC layers are model-agnostic, but each additional file must be validated with
"Validate" and a real generation.

## Storage locations

- Imported and auto-discovered models: `%ProgramData%\WallpaperAI\models\`
  (override: `WALLPAPER_AI_DATA_DIR`). Files copied into this folder outside the
  Import flow are detected automatically by periodic rescans (every 10 s) and on
  every models/LoRAs list request.
- Model metadata: `wallpaper.db` in the same directory.
- The repository's development copy lives in `models\` and is hard-linked into
  test data directories by test scripts.

## Hardware / backend notes

- The model file is loaded by the engine into RAM or VRAM depending on backend.
  The 1.46 GiB Q4_0 file plus activation buffers must fit; see Quiet mode's
  memory budget check, which estimates model size plus resolution-dependent
  activation memory before allowing a quiet job.
- CPU inference is slow on low-end CPUs (tens of seconds to minutes per small
  image; see `docs\TEST_RESULTS.md`). CUDA or Vulkan engines, when built,
  accelerate the same model; they are not built/verified in this delivery.
- Larger resolutions and step counts substantially increase time and memory.
  512×512 at 20 steps is the intended default but is slow on CPU-only,
  low-RAM machines; reduce size/steps for quick tests.
