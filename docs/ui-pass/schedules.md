# Nightshift Control

**Key decisions**
- A 56px icon rail and 34px monitor rack frame Schedules. Cyan marks active underlines, focus, and the single primary action.
- The header pairs the live scheduler line with Pause/Resume and `New schedule`. Hairline cards carry a mode glyph, mode/Disabled badges, Next/Last timings, and Edit/Run/Delete (red).
- The 760×616 editor uses 24px gutters, fixed header/footer, and a scrollable body; hairlines separate groups, not cards. Mode and backend are underline segmented switches; checkboxes stay square.
- Idle minutes appears only with Require idle; CPU/RAM limits sit beside a deferral note. Hover, focus, disabled, confirm-delete, validation, pause, and empty states work.

**Slint map (`appwindow.slint`)**
- `AppColors`: graphite, hairline, cyan, red/amber palette.
- `NavItem`: 40px icon-only tile in 56px rail; 2px bottom underline replaces the 3px side stripe.
- `PButton`, `PInput`, `PTextArea`, `PCheck`, `ChoiceRow`, `SectionTitle`, `Pill`: 4px radii, accent focus border, compact heights, outlined badges.
- Schedules page (`1079–1246`): rebuild header and cards (drop `s-card` stripe, add timing column); keep `schedules`, `scheduler-paused`, `toggle-pause`, `new-schedule`.
- Dialog (`1895–2371`): 760×616 panel, 24px padding, fixed 58px header/footer; replace mode/backend `PButton` loops with segmented controls; keep all `sch-*` bindings and `sch-error`.
