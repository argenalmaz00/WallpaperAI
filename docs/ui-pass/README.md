# Nightshift Control — UI pass design references

Design comps and notes for the `ui/nightshift-control` branch, which restyles the
Slint GUI (`crates/wallpaper-gui/ui/appwindow.slint` and the palette functions in
`crates/wallpaper-gui/src/main.rs`) into a graphite, single-accent control room:
`#0b0e12` canvas, `#11161c` panels, 1px `#1e252e` hairlines, one electric cyan
`#3fd2f5` for primary action / active / focus / selection, Bahnschrift headings,
Segoe UI Variable Text body, Cascadia Mono for metrics and paths.

> **These are HTML design references, not screenshots of the running app.** The
> PNGs in this folder were rendered from the `.html` comps at 1120×664. The app
> itself was **not compiled or rendered** when this branch was prepared (no Rust
> toolchain was available), so the comps show the intended direction; the actual
> Slint result may differ in spacing and detail and needs a `cargo build` and a
> visual pass by a reviewer.

## Comp → implementation map

| Comp | Image | Mainly implemented in | Notes |
|---|---|---|---|
| Schedules + editor dialog | ![Schedules](schedules.png) | Pass 3 — Schedules page, schedule dialog | Hairline cards with mode/Disabled pills, 760×616 editor with fixed header/footer and hairline section rules. Mode/backend switches stay `PButton` rows instead of segmented controls. |
| Settings | ![Settings](settings.png) | Pass 4 — Settings page | Model/LoRA rows as table rows with Default pill, danger Remove, mono paths. No settings sub-navigation (needs new Rust state). |
| History | ![History](history.png) | Pass 5 — History page | Panel cards, mono meta, primary Apply / danger Delete. Keeps the existing horizontal list; the 3-column gallery and inspector are follow-ups. |
| Generate + App shell / Setup | ![App shell and first-run Setup](shell-setup.png) | Pass 2 (rail, monitor), Pass 5 (Generate), Pass 6 (Setup) | 64px icon rail with accent tile + dot, 34px Backend monitor footer, first-run checklist panel. No custom title bar or context strip yet. |
| Status & Logs / Design system | ![Status and logs](system.png) | Pass 2, Pass 5, Pass 6 | Token sheet; Status & Logs restyled from the same conventions (no dedicated comp). |
| Now / Overview (proposed) | ![Overview](overview.png) | Not implemented | Concept for a future wallpaper-first "Now" page; needs `main.rs` changes. |

Every comp also has a short `.md` note (`schedules.md`, `settings.md`, `history.md`,
`shell-setup.md`, `system.md`, `overview.md`) and the matching `.html` source.

## Token map (`AppColors`)

| Token | Value | Use |
|---|---|---|
| `bg` | `#0b0e12` | window canvas |
| `rail` | `#0c0f13` | icon rail |
| `panel` / `panel2` | `#11161c` / `#161c24` | cards, bars, hover |
| `input`, `input-border`, `input-disabled` | `#0c1117`, `#1e252e`, `#10151b` | fields |
| `border`, `border-strong` | `#1e252e`, `#2c3641` | hairlines |
| `text`, `muted`, `faint`, `disabled-text` | `#eef2f6`, `#b9c4d0`, `#93a0af`, `#6c7884` | type ramp |
| `accent`, `accent-dark`, `accent-soft`, `on-accent` | `#3fd2f5`, `#27b4d8`, `rgba(63,210,245,.12)`, `#03151c` | primary / active / focus |
| `ok`, `warn`, `danger`, `danger-soft` | `#56d3a3`, `#f0b24a`, `#ff8080`, `rgba(255,128,128,.12)` | status |

## What deliberately did not change

- All Rust↔Slint contracts: no root property, callback or element id was renamed
  or removed, and every `@tr(...)` string is byte-identical to `main` (293).
- Behaviour and layout structure (only surfaces, type, colours and spacing were
  retuned; the Settings sub-nav, History grid/inspector, dialog segmented
  controls and a custom title bar would need Rust-side work).
- `apply_theme` now always applies the dark palette: the Appearance setting and
  the Windows accent colour are intentionally ignored on this branch.

## Commits

1. `UI pass 1` — Nightshift Control palette and fixed cyan accent
2. `UI pass 2` — graphite controls, 64px icon rail, compact monitor footer
3. `UI pass 3` — Schedules page and schedule editor dialog
4. `UI pass 4` — Settings sections, model and LoRA rows
5. `UI pass 5` — Generate and History pages
6. `UI pass 6` — Status & Logs console, first-run Setup, Weather placeholder
7. `Docs:` — these comps and notes
