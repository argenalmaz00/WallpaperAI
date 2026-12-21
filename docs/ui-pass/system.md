# Nightshift Control — Wallpaper AI

Dark control room for living wallpapers: graphite chrome, one electric cyan accent, media-first previews, dense Operate-mode controls.

## Decisions
1. **One dark world.** No light theme, no palette swap. Surfaces step window → rail → panel → raised, divided by 1 px hairlines, not shadows.
2. **Accent is rationed.** `#3fd2f5` marks primary action, active nav, focus and selection only; destructive actions use a 12% red tint.
3. **Type by role.** Bahnschrift for Display/Title/Section, Segoe UI Variable for Body/Label/Caption, Cascadia Mono for metrics, tabular numerals throughout.
4. **Precise controls.** 28 px height, radius 4/6/8/full, 2 px focus ring (2 px offset), motion 120/180/260 ms on `cubic-bezier(.16, 1, .3, 1)`.
5. **One icon family.** 24 grid, 1.7 stroke, 12 glyphs; no emoji.

## Tokens
surface-0 `#0b0e12` · surface-1 `#11161c` · surface-2 `#161c24` · rail `#0c0f13` · input `#0c1117` · hover `#1a222c` · hairline `#1e252e` · hairline-strong `#2c3641` · text-1 `#eef2f6` · text-2 `#b9c4d0` · text-3 `#93a0af` · disabled `#6c7884` · accent `#3fd2f5` · accent-hover `#6fdcff` · accent-pressed `#27b4d8` · accent-ink `#03151c` · accent-soft `rgba(63,210,245,.12)` · success `#56d3a3` · warning `#f0b24a` · danger `#ff8080` · info `#7fb6ff` · selection `#1e4b59` · focus halo `rgba(63,210,245,.22)`
