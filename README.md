# Tasks (`todo-rust-native`)

A fast, lightweight, pure-Rust Windows desktop to-do app styled with **Material Design 3**, native **Segoe UI / Cascadia Mono** typography, and animated **2D cat mood icons**.

## Features (v0.7.0)

- **Animated 2D cat mascot & task moods:**
  - **Active cat:** Periodic natural eye blink for normal active tasks.
  - **Sleeping cat:** Cozy breathing & drifting `z` for completed tasks.
  - **Hurry cat:** Urgent wiggle & pulsing `!` for overdue and high-priority tasks.
- **Always-on-top Mini Widget (`Ctrl+M`):** Pin a slim floating corner card (`320×290`) showing your cat mood and top 3 active tasks.
- **Global Quick-Add Hotkey (`Ctrl+Shift+Space`):** Summon Tasks from anywhere on Windows and focus the input box instantly.
- **Natural-language due-time parsing:** Type `"call mom tomorrow 6pm"`, `"stretch in 20m"`, or `"deep work in 1h 30m"` with a live auto-due preview badge.
- **Subtasks / checklists:** Expandable per-task checklists with `done/total` progress badges.
- **Drag-and-drop reordering:** Reorder tasks directly in the list (when Sort is *Manual*) with grip dots and a drop insertion line.
- **Daily streak & weekly stats:** Tracks consecutive days and weekly completed task counts.
- **Custom tags & colors:** Create and remove your own color-coded tags inside **Settings**.
- **Morning digest notification:** Optional daily summary notification at your chosen hour.
- **Font scale & Compact density:** Slider (`0.85×–1.25×`) and compact layout toggle in **Settings**.
- **Branded Windows notifications & taskbar identity:** Native `SetCurrentProcessExplicitAppUserModelID` + byte-exact `tasks.ico` refresh so notifications show **Tasks** with your 2D cat icon.
- **Backup Export & Import:** Export timestamped JSON backups and restore (Merge or Replace) right inside **Settings**.
- **Automated CI/Releases:** GitHub Actions workflow (`.github/workflows/release.yml`) tests, compiles, builds the Inno Setup installer, and publishes releases on `v*` tags.

## Build & Run

```powershell
cargo test --release
cargo run
cargo build --release
```

Output executable: `target\release\todo-rust-native.exe`  
Data location: `%LOCALAPPDATA%\RustTodo\` (`tasks.json`, `settings.json`, `tasks.ico`)
