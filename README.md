# Tasks (`todo-rust-native`)

A fast, lightweight, pure-Rust Windows desktop to-do app styled with **Material Design 3** and native **Segoe UI / Cascadia Mono** typography.

## Features (v0.3.0)

- **Kanban Board & List views:** Toggle between **List** and a 3-column **Board** (**To Do**, **In Progress**, **Done**) with drag-and-drop, floating preview cards, one-click `<-` / `->` move buttons, and inline column quick-add (`+`).
- **System tray & background reminders:** Closing the window keeps the app running in the tray (right-click **Open Tasks / Quit**, left-click to restore). Due-time notifications fire every 5 seconds even while hidden.
- **Start at Windows login & start minimized:** Optional `--minimized` auto-launch argument so it opens quietly in the tray when you sign in.
- **Visual date & time picker + quick presets:** Clickable calendar grid, hour/minute steppers, plus **+1m**, **+1h**, **6 PM**, and **Tomorrow 9 AM** presets.
- **Recurring tasks & snooze:** *Daily*, *Weekdays*, and *Weekly* recurrence automatically schedules the next occurrence when checked off. Overdue tasks include one-click **+15m / +1h** snooze chips.
- **Priorities, categories & notes:** *High / Med / Low* priority accent stripes, color-coded tags (*Work*, *Personal*, *Study*, *Errands*), and optional task notes.
- **Live search, filtering & sorting:** Instant search across titles, notes, and tags; **All / Active / Done** segmented tabs; tag filters; and **Manual / Due soon / Priority / Newest** sorting.
- **Undo delete toast:** 5-second undo bar after deleting a task.
- **Customization & backups:** Light/Dark mode, 5 Material 3 accent colors (*Blue*, *Violet*, *Teal*, *Green*, *Amber*), notification toggle, and timestamped **JSON backup export** to Documents/Downloads.

## Build & Run

Requires [Rust](https://rustup.rs/) and Visual Studio C++ Build Tools on Windows.

```powershell
# Run in development
cargo run

# Build standalone release executable
cargo build --release
```

The compiled executable is created at `target\release\todo-rust-native.exe`.

## Data storage

- Tasks: `%LOCALAPPDATA%\RustTodo\tasks.json`
- UI settings: `%LOCALAPPDATA%\RustTodo\settings.json`

## Version management

See [CHANGELOG.md](CHANGELOG.md) for release history. Use semantic Git tags (e.g. `v0.2.0`, `v0.2.1`) to track releases.
