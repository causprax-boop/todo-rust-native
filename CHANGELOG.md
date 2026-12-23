# Changelog

All notable changes to **Tasks (`todo-rust-native`)** are documented in this file.

## [0.7.0] - 2026-12-23

### Added
- **Animated 2D cat moods:** Periodic eye blink on **Active**, cozy breathing & drifting `z` on **Sleep**, and subtle wiggle & pulsing `!` on **Hurry**.
- **Always-on-top Mini Widget mode (`Ctrl+M`):** Floating `320×290` corner card showing the cat mood and top 3 active tasks.
- **Global Quick-Add Hotkey (`Ctrl+Shift+Space`):** Win32 `RegisterHotKey` wakes Tasks from the tray and focuses the task box immediately.
- **Natural-language due-time parsing (`src/nlp.rs`):** Extracts phrases like `"in 20m"`, `"in 1h 30m"`, `"tomorrow 9am"`, `"today at 6:30pm"`, `"gym 6pm"` with a live auto-due preview badge.
- **Subtasks / checklists:** Expandable per-task checklists with `done/total` progress badges (also copied reset when a recurring task rolls over).
- **Drag-and-drop reordering** in List view (when Sort is *Manual*) with grip dots and glowing insertion line.
- **Daily streak & weekly completion stats** badge in the header.
- **Custom tags & colors:** Create and delete custom tags with 6 color swatches in **Settings** (100% backward-compatible with old enum tags).
- **Morning digest notification:** Optional daily summary at a configurable hour.
- **Font size slider (`0.85×–1.25×`) & Compact mode** toggle in **Settings**.
- **Import / restore JSON backup** (Merge or Replace) scanning Documents, Downloads, and AppData for `tasks-backup-*.json`.
- **Native taskbar identity** via `SetCurrentProcessExplicitAppUserModelID("Tasks.RustTodo")`.
- **GitHub Actions CI/Release workflow** (`.github/workflows/release.yml`) for automated testing, Windows builds, installer packaging, and release publishing on `v*` tags.

### Fixed
- Byte-exact `tasks.ico` refresh check in `ensure_notification_identity()` so icon updates with identical byte size always overwrite cleanly on upgrade.

## [0.6.0] - 2026-12-23

### Added
- **2D Cat App Icon:** Replaced the checkmark icon with a cute flat 2D vector cat icon across the window, taskbar, system tray, Windows toast notifications, and installer (`tasks.ico` 16–256px).
- **2D Cat Mood Icons for tasks:**
  - **Sleeping cat (`CatMood::Sleep`):** Completed tasks & "All tasks sleeping!" empty state (closed eyes + floating `z`).
  - **Active cat (`CatMood::Active`):** Normal active tasks (bright sparkly eyes, pink ears/nose & whiskers).
  - **Hurry cat (`CatMood::Hurry`):** Overdue & High-priority tasks (red alert body, wide eyes, surprised mouth & `!`).
- **Dynamic Header Cat Mascot:** Changes mood automatically based on your list (Hurry if any overdue, Sleep when all done, Active otherwise), with matching cat status subtitle.

## [0.5.0] - 2026-12-23

### Removed
- Completely removed the Kanban Board view, `TaskStatus`, `kanban_view` setting, and board-only controls (`Ctrl+B`, drag-and-drop, column quick-add, `In Progress` pill badge, and unused Win32 resize/icon helpers).
- Existing `tasks.json` and `settings.json` files remain 100% compatible (old `status` and `kanban_view` fields are safely ignored).

### Improved
- Streamlined back into a single, super-clean, lightweight **Tasks** desktop app (`560×740`) with branded Windows notifications, system tray, single-instance wake, recurrence, snooze, priorities, tags, search, sorting, undo toast, atomic JSON saves, and backup export.

## [0.4.1] - 2026-12-23

### Fixed
- **Branded Windows notifications (no longer shows "Windows PowerShell"):** Registered a per-user `AppUserModelId` (`Tasks.RustTodo`) under `HKCU\Software\Classes\AppUserModelId\Tasks.RustTodo` with `DisplayName = "Tasks"` and the embedded Material Blue checkmark icon (`tasks.ico`), both on app startup and inside the Inno Setup installer.
- Added a **Test notification** button in **Settings**.

## [0.4.0] - 2026-12-23

### Changed
- **Redesigned into two separate, dedicated workspaces:**
  - **To-Do List page:** Clean, focused single-column task manager (`560×740`) with full composer, progress bar, search, sort, filters, and tags — zero Kanban clutter.
  - **Kanban Board page:** Full-height, spacious 3-column board (`1080×720`) with its own slim toolbar (board search, tag filters, sort, `+ New Card` toggle), colored column top accent bars, generous card padding, subtle hover borders, smooth drag-and-drop reordering, WIP indicator, quick-add inside **To Do** / **In Progress**, and **Clear** inside **Done**.
- **Top navigation tabs (`To-Do List` | `Kanban Board`)** cleanly switch workspaces (also via `Ctrl+B`), sharing the exact same `tasks.json` data.
- **Reliable Win32 window resizing (`SetWindowPos`):** Switching between **To-Do List** and **Kanban Board** (and launching directly into either) now resizes the window reliably to proper dimensions (scaled by DPI and clamped to screen size), fixing cramped Kanban columns.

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
