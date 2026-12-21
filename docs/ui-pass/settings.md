# Quiet Current — Settings

**Direction:** Graphite control-room restraint: Wallpaper Engine’s dark chrome, blue-cyan active signal and compact precision, rebuilt around Wallpaper AI’s local-only truth.

**Key decisions**
1. Three columns: 64 px icon rail, 180 px settings index, scrollable pane with fixed title/Save bar. Models lands first.
2. Accent marks only selection, primary actions and the default model; Ready uses quieter green.
3. Models read as a table, not cards: tabular size, mono path chip, green Ready, compact actions. Delete is disabled on the default model.
4. Bahnschrift titles, Segoe UI Variable labels, Cascadia Mono for sizes, paths and monitor data. Text pairs clear 4.5:1.
5. Backend monitor is a 36 px hairline footer: six metrics, PID, refresh cadence.

**Slint map**
- `AppColors`: replace Fluent tokens with graphite, accent, ok, danger.
- `PButton`, `PInput`, `PCheck`: flatter radius, hairline borders, tinted active states; add `Segmented`, `SettingsRow`.
- Navigation (662–776): sidebar becomes icon rail; split Settings `VerticalLayout` (1309–1626) into sub-nav and `ScrollView`.
- `ModelRow`: add path, default tint, `Set default`/`Verify`/`Delete`; reuse `set-default-model`, `probe-model`, `remove-model`.
- Monitor (1836–1876): single-row footer.
