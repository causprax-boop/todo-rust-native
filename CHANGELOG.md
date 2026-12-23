# Changelog

All notable changes to **Tasks (`todo-rust-native`)** are documented in this file.

## [0.3.0] - 2026-12-23

### Added
- **Kanban Board view** with **List | Board** switcher in the header (persisted in `settings.json`).
- Three columns: **To Do**, **In Progress**, and **Done** with color-coded header dots and live count badges.
- Drag-and-drop cards between columns with floating preview and drop-zone highlighting, plus one-click `<-` / `->` move buttons.
- Inline quick-add (`+`) directly inside **To Do** and **In Progress** columns.
- Smart viewport resizing when switching between **Board** (`960×740`) and **List** (`540×720`) views.
- Backward-compatible `TaskStatus` field (`Todo` / `InProgress` / `Done`) with **In Progress** pill badge synced across both List and Board views.

## [0.2.0] - 2026-12-23

### Added
- System tray icon (`tray-icon`) with **Open Tasks**, **Quit**, left-click restore, and **Close to tray**.
- Background reminder thread checking due tasks every 5 seconds even while the window is hidden.
- **Start minimized to tray** option (`--minimized` flag with Windows auto-launch).
- Visual calendar date & time picker and quick presets (`+1m`, `+1h`, `6 PM`, `Tmrw 9a`).
- Recurring tasks (`Daily`, `Weekdays`, `Weekly`) with automatic rollover on completion.
- One-click overdue snooze chips (`+15m`, `+1h`).
- Priorities (`High`, `Medium`, `Low`), color-coded categories (`Work`, `Personal`, `Study`, `Errands`), and optional task notes.
- Live search bar, category filter chips, and sorting (`Manual`, `Due soon`, `Priority`, `Newest`).
- Undo delete toast banner (5 seconds).
- Settings panel with 5 Material 3 accent colors, toggles, and JSON backup export.
- Modular source layout: `src/model.rs`, `src/theme.rs`, `src/icons.rs`, `src/main.rs`.

## [0.1.0] - 2026-12-23

### Added
- Initial pure-Rust `eframe`/`egui` Windows to-do app with Material Design 3 styling, Segoe UI + Cascadia Mono fonts, procedural icon, light/dark mode, Windows auto-launch, and scheduled due-time notifications.
