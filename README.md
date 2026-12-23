# Tasks (`todo-rust-native`)

A fast, lightweight, pure-Rust Windows desktop to-do app styled with **Material Design 3** and native **Segoe UI / Cascadia Mono** typography.

## Features (v0.5.0)

- **Clean, focused Material Design 3 To-Do List:** Native **Segoe UI** & **Cascadia Mono** typography, Light/Dark mode, and 5 accent colors (*Blue*, *Violet*, *Teal*, *Green*, *Amber*).
- **Branded Windows notifications:** Registers `Tasks.RustTodo` per-user `AppUserModelId` so notifications show **Tasks** with your app icon (instead of Windows PowerShell). Includes a **Test notification** button in **Settings**.
- **System tray & background reminders:** Closing the window hides it to the tray (left-click/double-click restores, right-click **Open Tasks / Quit**). Single-instance wake pops the existing window forward if launched again. Due-time reminders fire every 5 seconds even while hidden.
- **Start at Windows login & start minimized:** Optional `--minimized` auto-launch argument so it opens quietly in the tray when you sign in.
- **Visual date & time picker + quick presets:** Clickable calendar grid, hour/minute steppers, plus **+1m**, **+1h**, **6 PM**, and **Tmrw 9a** presets.
- **Recurring tasks & snooze:** *Daily*, *Weekdays*, and *Weekly* recurrence automatically schedules the next occurrence when checked off. Overdue tasks include one-click **+15m / +1h** snooze chips.
- **Priorities, categories & notes:** *High / Med / Low* priority accent stripes, color-coded tags (*Work*, *Personal*, *Study*, *Errands*), and optional task notes.
- **Live search, filtering & sorting:** Instant search (`Ctrl+K` / `Ctrl+F`) across titles, notes, and tags; **All / Active / Done** segmented tabs; tag filters; and **Manual / Due soon / Priority / Newest** sorting.
- **Undo delete toast & safe backups:** 5-second undo bar after deleting a task, atomic JSON saves, and timestamped **JSON backup export** to Documents/Downloads.

## Build & Run

Requires [Rust](https://rustup.rs/) and Visual Studio C++ Build Tools on Windows.

```powershell
# Run unit tests
cargo test --release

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

See [CHANGELOG.md](CHANGELOG.md) for release history. Use semantic Git tags (e.g. `v0.5.0`) and GitHub Releases to track versions and installers.
