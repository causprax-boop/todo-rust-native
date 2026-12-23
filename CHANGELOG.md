# Changelog

All notable changes to **Tasks (`todo-rust-native`)** are documented in this file.

## [0.3.2] - 2026-12-23

### Fixed
- **Window stuck hidden / fails to reopen from tray:** Replaced `ViewportCommand::Visible(false/true)` and background `ViewportCommand::Close` with direct Win32 `HWND` calls (`ShowWindow`, `SetForegroundWindow`, `PostMessageW(WM_CLOSE)`) captured via `raw-window-handle`. Restoring from the system tray and quitting now work immediately even when `egui::update()` is paused while hidden.
- **Single-instance wake-up:** Launching `todo-rust-native.exe` or clicking a shortcut while it is already running in the tray now signals the existing instance (`Local\RustTodoWakeEvent`) to pop its window straight to the foreground instead of leaving a hidden window behind.
- Tray left-click, double-click, and **Open Tasks** menu item all reliably restore and focus the window.

## [0.3.1] - 2026-12-23

### Improved
- **Zero-clone frame loop:** Cached `tasks`, `settings`, and `M3Palette` locally in `TodoApp` with a `version` sync counter — eliminating per-frame deep clones and redundant mutex locks.
- **Atomic safe persistence:** Saves `tasks.json` and `settings.json` via temporary file + atomic rename so a crash or power loss can never corrupt saved data.
- **Strictly unique task IDs:** Monotonic atomic ID generator prevents ID collisions when adding/rolling over tasks rapidly.
- **Major Kanban Board upgrades:**
  - True **drag-and-drop reordering** both within and across columns with a crisp **insertion indicator line**.
  - Dedicated drag grip handle (`⋮⋮`) with `Grab` / `Grabbing` cursors (never conflicts with buttons!).
  - Vector-painted chevron **Move Left / Right** buttons instead of ASCII arrows.
  - One-click **Snooze (`+15m` / `+1h`)** chips directly on overdue Kanban cards.
  - **WIP indicator** badge on **In Progress** when 4+ tasks are active.
  - **Clear** button directly in the **Done** column header.
  - Compact single-row composer bar in **Board** mode (with expandable options toggle) for 35%+ more vertical card space.
  - Fixed startup window sizing when launching directly into **Board** view (`980×740`).
  - Added **Status** dropdown (`To Do` / `In Progress` / `Done`) inside inline card editing + validation error display inside the card.
  - Fixed quick-add focus stealing bug and clipped left accent bars cleanly inside `ScrollArea`.
- **Keyboard shortcuts:** `Ctrl+B` toggles **List / Board**, `Ctrl+F` / `Ctrl+K` focuses Search.
- Added unit tests in `src/model.rs` covering legacy migration, status sync, date validation, leap years, and weekday recurrence.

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
