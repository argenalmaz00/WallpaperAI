# Projection Booth — Shell + Setup

**Direction:** Graphite projection booth, one electric cyan signal, a first-run page that reads as a checklist.

**Key decisions**
1. Chrome frame `#0b0e12` (title bar, 64px rail, 36px context strip, 32px monitor) around a `#0e1115` canvas.
2. Rail active: tinted tile, full accent border, 4px dot above the icon; no left bars. Generate stays active — Setup is its pre-model state.
3. Context strip shows “Service: Running · CUDA · RTX 4060”. Clicking previews the red unavailable banner and the monitor’s offline line.
4. Setup splits 584/368: heading, local-only promise, drop zone, recommended Q4_0 file, destination path left; “How it works” and two facts right.
5. Bahnschrift headings, Segoe UI body, Cascadia Mono numerics.

**Slint map**
- `AppColors`: swap Fluent tokens for graphite (`chrome`, `line`, `text-2`, `accent`, `accent-soft`, `danger-soft`).
- `AppWindow`: `default-font-family: "Segoe UI Variable Text"`; sizes unchanged. Add 32px `TitleBar` (needs `no-frame` custom chrome).
- `NavItem`: 64px rail, icon above 9.5px label; drop the 3px bar; `selected` → tint + border + dot.
- New `ContextStrip` bound to `service-available`, `backend-label`, `device-label`.
- Monitor block 58px → 32px single line; `format_app_metrics` adds install size.
- Page 5 → `SetupPage`; `DropArea` → `import-model()` / `import-dropped(path)`.
