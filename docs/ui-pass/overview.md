# Afterglow

A hero-first control room: the living wallpaper is the only bright surface; solid graphite chrome and one electric cyan accent recede around it.

## Key decisions
- **Wallpaper is the room.** A full-bleed procedural aurora-and-fjord SVG; one 38-second drift (disabled for reduced motion) is the only authored motion.
- **Overlay, never split.** Solid “Currently applied” deck, live/next stack, quick-prompt composer and six-frame recent strip float on the scene. No glass, no nested cards.
- **Operate density.** Bahnschrift titles, Segoe UI controls, Cascadia Mono metrics, 1px hairlines, persistent Backend monitor.
- **Working states.** Step 18/28 = 64% with 28 ticks; Cancel reveals an idle state; chips and composer grow the queue; Pause, Apply next and Regenerate respond.

## Slint map
- `AppWindow.current-page`: make `Now` the default page and first sidebar entry.
- Sidebar `Rectangle` (200px): convert to a 56px icon rail using `NavItem` icons; move `status-color` / `status-text` into a top bar.
- Page 0 preview `Rectangle`: replace with `HeroScene` plus overlay panels; extract the Backend monitor into `BackendMonitor`, fed by `root.app-monitor-text`.
- Bind existing `active-job-title`, `active-progress`, `active-job-detail`, `jobs`, `schedules`, `scheduler-paused`, `history`; reuse `cancel-active()`, `regenerate()`, `toggle-pause()`; add `apply-next()` and `quick-generate(string)`.
- `AppColors`: replace Fluent values with graphite/cyan, keeping token names.
