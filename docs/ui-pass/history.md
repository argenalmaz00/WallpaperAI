# Night Shift Gallery — History

Wallpapers lead; chrome is a quiet control room. Cyan (`#46d7ff`) carries selection, focus and Apply; the rest is graphite, hairlines, Bahnschrift, Segoe UI Variable and Cascadia Mono.

**Key decisions**
- Three-column 16:9 gallery, 24 generations (nine procedural SVG scenes, fifteen filtered variants), search, empty state, and a hover/focus/selection Apply / Show / Save image / Delete scrim.
- Selection and application are separate: cyan outline and action row versus an "On desktop" badge; Delete alone is red.
- Inspector: larger preview, full prompt and negative prompt, nine properties; every item fits without scrolling.
- "Model unavailable" is an amber badge, dimmed model chip and amber inspector value, not a disabled card.
- One authored motion: the chosen preview settles into the inspector over 340 ms, with reduced-motion fallback.

**Slint map (`appwindow.slint`)**
- `AppColors`: replace Fluent tokens; restyle `PButton` and `PInput`.
- `HistoryRow`: add model, backend, steps, cfg, seed, sampler, width, height, created-at, file-size, negative-prompt, model-missing, applied.
- Root: add `history-selected-id`, `history-disk-mb`, `history-applied-id`.
- Page 2 (1248–1306): three-column `HistoryCard` grid, header, `HistoryInspector`.
- Lines 663–776: 56 px icon rail replaces the 200 px sidebar.
- Lines 1836–1876: extract `MonitorStrip` with six metrics.
