// Hide the extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod icons;
mod model;
mod nlp;
mod notepad;
mod sync;
mod theme;
mod win_util;

use auto_launch::{AutoLaunch, AutoLaunchBuilder};
use chrono::{Datelike, Duration as ChronoDuration, Local, NaiveDate, NaiveDateTime, NaiveTime};
use eframe::egui::{
    self, Align, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Frame, IconData, Key,
    Layout, Margin, Pos2, Rect, RichText, Sense, Shadow, Stroke, Vec2, ViewportCommand,
};
use icons::{
    build_app_icon_rgba, icon_button, paint_brand_cat_badge, paint_cat_face, paint_clock_icon,
    paint_grip_dots, paint_icon, CatMood, Icon,
};
use model::{
    cleanup_orphaned_attachments, copy_image_into_attachments, days_in_month,
    delete_attachment_file, export_backup, extract_urls_from_text, extract_youtube_id,
    find_latest_backup, format_friendly_due, generate_wifi_pin, get_attachments_dir, get_data_dir,
    import_backup_file, is_allowed_image_filename, is_safe_web_url, is_task_overdue,
    load_settings, load_tasks, normalize_url, now_epoch_ms, parse_optional_due, preset_today_18,
    preset_tomorrow_9, save_rgba_image_into_attachments, save_settings_to_disk, save_tasks_to_disk,
    AccentColor, CustomTag, Filter, Priority, Recurrence, SortOrder, Subtask, SyncMethod, Task,
    TaskLink, UiSettings, APP_NAME, DATE_FORMAT, DUE_FORMAT,
};
use nlp::extract_natural_due;
use notepad::{
    apply_format_at_cursor, render_link_card, render_markdown_preview, render_youtube_embed_card,
    NotepadAssets,
};
use sync::{
    detect_local_ip, friendly_now, paint_qr_code, perform_outbound_sync, SyncLocalSnapshot,
    SyncOutcome, WifiSyncServer,
};
use notify_rust::Notification;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use theme::{bold_text, install_modern_fonts, semibold_text, M3Palette};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

const APP_USER_MODEL_ID: &str = "Tasks.RustTodo";
const APP_ICON_ICO: &[u8] = include_bytes!("../installer/tasks.ico");

// ============================================================================
// Shared Background State (Reminders + Digest + Tray + Hotkey)
// ============================================================================

struct SharedState {
    tasks: Vec<Task>,
    notifications_enabled: bool,
    morning_digest_enabled: bool,
    morning_digest_hour: u32,
    last_digest_date: Option<String>,
    save_path: PathBuf,
    settings_path: PathBuf,
    settings_snapshot: UiSettings,
    quit_requested: bool,
    hotkey_focus_composer: bool,
    hwnd: AtomicIsize,
    version: u64,
    settings_version: u64,
}

#[derive(Clone)]
struct Toast {
    message: String,
    expires_at: Instant,
    undo_task: Option<(usize, Task)>,
}

struct DatePickerState {
    open: bool,
    year: i32,
    month: u32,
    selected_day: u32,
    hour: u32,
    minute: u32,
}

impl DatePickerState {
    fn from_now() -> Self {
        let now = Local::now().naive_local();
        Self {
            open: false,
            year: now.year(),
            month: now.month(),
            selected_day: now.day(),
            hour: chrono::Timelike::hour(&now).min(23),
            minute: (chrono::Timelike::minute(&now) / 5) * 5,
        }
    }

    fn formatted(&self) -> String {
        let max_d = days_in_month(self.year, self.month);
        let day = self.selected_day.clamp(1, max_d);
        let date = NaiveDate::from_ymd_opt(self.year, self.month, day)
            .unwrap_or_else(|| Local::now().naive_local().date());
        let time = NaiveTime::from_hms_opt(self.hour.min(23), self.minute.min(59), 0).unwrap();
        NaiveDateTime::new(date, time).format(DUE_FORMAT).to_string()
    }
}

// ============================================================================
// Main Application Struct
// ============================================================================

#[derive(PartialEq, Clone, Copy, Debug, Default)]
enum AppTab {
    #[default]
    Tasks,
    CurrentTask,
}

type SyncJobResult = Result<SyncOutcome, String>;

struct TodoApp {
    tasks: Vec<Task>,
    settings: UiSettings,
    palette: M3Palette,
    seen_version: u64,
    seen_settings_version: u64,

    shared: Arc<Mutex<SharedState>>,
    settings_path: PathBuf,
    auto_launch_path: Option<String>,
    autostart_enabled: bool,

    _tray_icon: Option<TrayIcon>,
    _single_instance: Option<win_util::SingleInstanceGuard>,
    stop_bg: Arc<AtomicBool>,

    // Composer state
    new_task_text: String,
    new_due_text: String,
    new_priority: Priority,
    new_category: String,
    new_recurrence: Recurrence,
    new_notes: String,
    show_composer: bool,
    show_composer_notes: bool,
    composer_focus_requested: bool,
    picker: DatePickerState,
    input_error: Option<String>,

    // Filter / Search / Sort
    filter: Filter,
    category_filter: Option<String>,
    show_search: bool,
    search_query: String,
    search_focus_requested: bool,
    sort_order: SortOrder,

    // Drag-reorder state (List view, Manual sort)
    dragging_task_id: Option<u128>,

    // Subtasks expansion & input
    expanded_subtasks: HashSet<u128>,
    subtask_draft: String,
    subtask_draft_task: Option<u128>,

    // Inline editing state
    editing_id: Option<u128>,
    editing_text: String,
    editing_due: String,
    editing_priority: Priority,
    editing_category: String,
    editing_recurrence: Recurrence,
    editing_notes: String,
    editing_error: Option<String>,

    // Settings custom tag draft & backup import preview
    new_tag_name: String,
    new_tag_color: u8,
    pending_import: Option<(PathBuf, Vec<Task>)>,

    // Sync engine state
    wifi_server: Option<WifiSyncServer>,
    sync_in_flight: bool,
    sync_status: String,
    sync_result_rx: Arc<Mutex<Option<SyncJobResult>>>,
    cached_local_ip: String,
    auto_sync_due_at: Option<Instant>,
    auto_sync_startup_pending: bool,

    // UI overlays & tabs
    active_tab: AppTab,
    current_task_id: Option<u128>,
    current_subtask_draft: String,
    notepad_assets: NotepadAssets,
    notepad_text: String,
    notepad_dirty_at: Option<Instant>,
    notepad_preview: bool,
    notepad_cursor: Option<(usize, usize)>,
    notepad_pending_cursor: Option<(usize, usize)>,
    // Focus timer state for Ongoing task
    timer_running: bool,
    timer_task_id: Option<u128>,
    timer_countdown_secs: Option<u32>,
    timer_elapsed_secs: f64,
    timer_last_tick: Option<Instant>,
    timer_done: bool,
    show_add_link: bool,
    new_link_url: String,
    new_link_title: String,
    new_link_error: Option<String>,
    show_settings: bool,
    toast: Option<Toast>,
    pending_hide_on_start: bool,
}

impl TodoApp {
    fn new(
        cc: &eframe::CreationContext<'_>,
        start_minimized_arg: bool,
        single_instance: Option<win_util::SingleInstanceGuard>,
    ) -> Self {
        let data_dir = get_data_dir();
        let save_path = data_dir.join("tasks.json");
        let settings_path = data_dir.join("settings.json");

        let tasks = load_tasks(&save_path);
        let _ = cleanup_orphaned_attachments(&tasks);
        let settings = load_settings(&settings_path);
        let palette = M3Palette::from_config(settings.dark_mode, settings.accent);
        let auto_launch_path = std::env::current_exe()
            .ok()
            .map(|p| p.to_string_lossy().to_string());

        let autostart_enabled =
            build_auto_launcher(auto_launch_path.as_deref(), settings.start_minimized)
                .and_then(|a| a.is_enabled().ok())
                .unwrap_or(false);

        install_modern_fonts(&cc.egui_ctx);
        palette.apply(&cc.egui_ctx, settings.font_scale);

        if settings.notifications_enabled {
            let active_count = tasks.iter().filter(|t| !t.completed).count();
            if active_count > 0 {
                send_notification(
                    "Pending Tasks",
                    &format!(
                        "You have {active_count} task{} waiting.",
                        if active_count == 1 { "" } else { "s" }
                    ),
                );
            }
        }

        // System tray
        let menu_open = MenuItem::with_id("open", "Open Tasks", true, None);
        let menu_quit = MenuItem::with_id("quit", "Quit", true, None);
        let tray_menu = Menu::new();
        let _ = tray_menu.append(&menu_open);
        let _ = tray_menu.append(&PredefinedMenuItem::separator());
        let _ = tray_menu.append(&menu_quit);

        let (rgba, w, h) = build_app_icon_rgba(settings.accent);
        let tray_icon = tray_icon::Icon::from_rgba(rgba, w, h).ok().and_then(|icon| {
            TrayIconBuilder::new()
                .with_tooltip("Tasks — Click to open (Ctrl+Shift+Space)")
                .with_menu(Box::new(tray_menu))
                .with_icon(icon)
                .build()
                .ok()
        });

        let pending_hide_on_start = start_minimized_arg && tray_icon.is_some();

        let raw_hwnd = match cc.window_handle() {
            Ok(wh) => match wh.as_raw() {
                RawWindowHandle::Win32(h) => h.hwnd.get(),
                _ => 0,
            },
            Err(_) => 0,
        };
        if settings.mini_mode {
            win_util::set_always_on_top(raw_hwnd, true);
        }

        let wake_event_raw = single_instance
            .as_ref()
            .map(|g| g.wake_event_raw())
            .unwrap_or(0);

        let shared = Arc::new(Mutex::new(SharedState {
            tasks: tasks.clone(),
            notifications_enabled: settings.notifications_enabled,
            morning_digest_enabled: settings.morning_digest_enabled,
            morning_digest_hour: settings.morning_digest_hour,
            last_digest_date: settings.last_digest_date.clone(),
            save_path,
            settings_path: settings_path.clone(),
            settings_snapshot: settings.clone(),
            quit_requested: false,
            hotkey_focus_composer: false,
            hwnd: AtomicIsize::new(raw_hwnd),
            version: 0,
            settings_version: 0,
        }));

        let stop_bg = Arc::new(AtomicBool::new(false));
        spawn_background_worker(
            Arc::clone(&shared),
            Arc::clone(&stop_bg),
            wake_event_raw,
            cc.egui_ctx.clone(),
        );

        let wifi_server = if settings.sync.wifi_server_enabled {
            WifiSyncServer::start(
                settings.sync.wifi_port,
                Arc::clone(&shared),
                cc.egui_ctx.clone(),
            )
            .ok()
        } else {
            None
        };
        let cached_local_ip = detect_local_ip();

        // Global hotkey Ctrl+Shift+Space wakes window and focuses task input
        let hk_shared = Arc::clone(&shared);
        let hk_ctx = cc.egui_ctx.clone();
        win_util::spawn_global_hotkey_listener(Arc::clone(&stop_bg), move || {
            let hwnd = if let Ok(mut s) = hk_shared.lock() {
                s.hotkey_focus_composer = true;
                s.hwnd.load(Ordering::Relaxed)
            } else {
                0
            };
            win_util::show_and_focus(hwnd);
            hk_ctx.request_repaint();
        });

        let auto_sync_startup_pending = settings.sync.auto_sync
            && matches!(
                settings.sync.method.effective(),
                SyncMethod::SharedFolder | SyncMethod::GitHubGist
            );

        Self {
            tasks,
            settings,
            palette,
            seen_version: 0,
            seen_settings_version: 0,
            shared,
            settings_path,
            auto_launch_path,
            autostart_enabled,
            _tray_icon: tray_icon,
            _single_instance: single_instance,
            stop_bg,
            new_task_text: String::new(),
            new_due_text: String::new(),
            new_priority: Priority::Medium,
            new_category: String::new(),
            new_recurrence: Recurrence::None,
            new_notes: String::new(),
            show_composer: false,
            show_composer_notes: false,
            composer_focus_requested: false,
            picker: DatePickerState::from_now(),
            input_error: None,
            filter: Filter::All,
            category_filter: None,
            show_search: false,
            search_query: String::new(),
            search_focus_requested: false,
            sort_order: SortOrder::Manual,
            dragging_task_id: None,
            expanded_subtasks: HashSet::new(),
            subtask_draft: String::new(),
            subtask_draft_task: None,
            editing_id: None,
            editing_text: String::new(),
            editing_due: String::new(),
            editing_priority: Priority::Medium,
            editing_category: String::new(),
            editing_recurrence: Recurrence::None,
            editing_notes: String::new(),
            editing_error: None,
            new_tag_name: String::new(),
            new_tag_color: 4,
            pending_import: None,
            wifi_server,
            sync_in_flight: false,
            sync_status: String::new(),
            sync_result_rx: Arc::new(Mutex::new(None)),
            cached_local_ip,
            auto_sync_due_at: None,
            auto_sync_startup_pending,
            active_tab: AppTab::Tasks,
            current_task_id: None,
            current_subtask_draft: String::new(),
            notepad_assets: NotepadAssets::new(),
            notepad_text: String::new(),
            notepad_dirty_at: None,
            notepad_preview: false,
            notepad_cursor: None,
            notepad_pending_cursor: None,
            timer_running: false,
            timer_task_id: None,
            timer_countdown_secs: Some(25 * 60),
            timer_elapsed_secs: 0.0,
            timer_last_tick: None,
            timer_done: false,
            show_add_link: false,
            new_link_url: String::new(),
            new_link_title: String::new(),
            new_link_error: None,
            show_settings: false,
            toast: None,
            pending_hide_on_start,
        }
    }

    fn sync_from_background(&mut self) {
        if let Ok(mut state) = self.shared.lock() {
            if state.version != self.seen_version {
                self.tasks = state.tasks.clone();
                self.seen_version = state.version;
            }
            if state.settings_version != self.seen_settings_version {
                self.settings.last_digest_date = state.last_digest_date.clone();
                self.settings.custom_tags = state.settings_snapshot.custom_tags.clone();
                self.settings.streak_days = state.settings_snapshot.streak_days;
                self.settings.last_completed_date =
                    state.settings_snapshot.last_completed_date.clone();
                self.settings.completed_history =
                    state.settings_snapshot.completed_history.clone();
                self.settings.sync.deleted_tombstones =
                    state.settings_snapshot.sync.deleted_tombstones.clone();
                self.settings.sync.last_sync_at =
                    state.settings_snapshot.sync.last_sync_at.clone();
                self.seen_settings_version = state.settings_version;
            }
            if state.hotkey_focus_composer {
                state.hotkey_focus_composer = false;
                self.show_settings = false;
                self.active_tab = AppTab::Tasks;
                self.show_composer = true;
                self.composer_focus_requested = true;
            }
        }

        // Poll completed outbound sync jobs (Folder / GitHub Gist)
        let finished = self.sync_result_rx.lock().ok().and_then(|mut s| s.take());
        if let Some(result) = finished {
            self.sync_in_flight = false;
            match result {
                Ok(out) => {
                    self.tasks = out.tasks;
                    self.settings.sync.deleted_tombstones = out.deleted;
                    self.settings.custom_tags = out.tags;
                    self.settings.streak_days = out.streak_days;
                    self.settings.last_completed_date = out.last_completed_date;
                    self.settings.completed_history = out.completed_history;
                    self.settings.sync.last_sync_at = Some(friendly_now());
                    if let Some(gid) = out.new_gist_id {
                        self.settings.sync.github_gist_id = gid;
                    }
                    self.sync_status = out.message.clone();
                    if let Ok(mut state) = self.shared.lock() {
                        save_tasks_to_disk(&state.save_path, &self.tasks);
                        state.tasks = self.tasks.clone();
                        state.version += 1;
                        self.seen_version = state.version;
                    }
                    save_settings_to_disk(&self.settings_path, &self.settings);
                    if let Ok(mut st) = self.shared.lock() {
                        st.settings_snapshot = self.settings.clone();
                        st.settings_version += 1;
                        self.seen_settings_version = st.settings_version;
                    }
                    self.show_toast(out.message, None);
                }
                Err(err) => {
                    self.sync_status = format!("Sync error: {err}");
                    self.show_toast(format!("Sync failed: {err}"), None);
                }
            }
        }
    }

    fn trigger_sync(&mut self, ctx: &egui::Context) {
        if self.sync_in_flight {
            return;
        }
        let cfg = self.settings.sync.clone();
        match cfg.method.effective() {
            SyncMethod::None | SyncMethod::Other => {
                self.show_toast("Select a sync method first", None);
                return;
            }
            SyncMethod::LocalWifi => {
                self.cached_local_ip = detect_local_ip();
                if self.wifi_server.is_none() {
                    match WifiSyncServer::start(
                        cfg.wifi_port,
                        Arc::clone(&self.shared),
                        ctx.clone(),
                    ) {
                        Ok(srv) => {
                            self.wifi_server = Some(srv);
                            self.update_settings(ctx, |s| s.sync.wifi_server_enabled = true);
                        }
                        Err(err) => {
                            self.sync_status = err.clone();
                            self.show_toast(err, None);
                            return;
                        }
                    }
                }
                self.sync_status = format!(
                    "Listening at http://{}:{} — tap Sync on phone",
                    self.cached_local_ip, cfg.wifi_port
                );
                return;
            }
            SyncMethod::SharedFolder | SyncMethod::GitHubGist => {}
        }

        self.sync_in_flight = true;
        self.sync_status = format!("Syncing via {}...", cfg.method.label());
        let snapshot = SyncLocalSnapshot {
            tasks: self.tasks.clone(),
            deleted: self.settings.sync.deleted_tombstones.clone(),
            tags: self.settings.custom_tags.clone(),
            streak_days: self.settings.streak_days,
            last_completed_date: self.settings.last_completed_date.clone(),
            completed_history: self.settings.completed_history.clone(),
        };
        let rx = Arc::clone(&self.sync_result_rx);
        let ctx_c = ctx.clone();
        thread::spawn(move || {
            let res = perform_outbound_sync(&cfg, &snapshot);
            if let Ok(mut slot) = rx.lock() {
                *slot = Some(res);
            }
            ctx_c.request_repaint();
        });
    }

    fn set_wifi_server_enabled(&mut self, ctx: &egui::Context, enabled: bool) {
        if enabled {
            self.cached_local_ip = detect_local_ip();
            let port = self.settings.sync.wifi_port;
            match WifiSyncServer::start(port, Arc::clone(&self.shared), ctx.clone()) {
                Ok(srv) => {
                    self.wifi_server = Some(srv);
                    self.sync_status =
                        format!("Server running on http://{}:{port}", self.cached_local_ip);
                    self.update_settings(ctx, |s| s.sync.wifi_server_enabled = true);
                }
                Err(err) => {
                    self.wifi_server = None;
                    self.sync_status = err.clone();
                    self.show_toast(err, None);
                    self.update_settings(ctx, |s| s.sync.wifi_server_enabled = false);
                }
            }
        } else {
            self.wifi_server = None;
            self.sync_status = "Wi-Fi server stopped".to_string();
            self.update_settings(ctx, |s| s.sync.wifi_server_enabled = false);
        }
    }

    fn persist_tasks(&mut self) {
        if let Ok(mut state) = self.shared.lock() {
            save_tasks_to_disk(&state.save_path, &self.tasks);
            state.tasks = self.tasks.clone();
            state.version += 1;
            self.seen_version = state.version;
        }
        if self.settings.sync.auto_sync
            && matches!(
                self.settings.sync.method.effective(),
                SyncMethod::SharedFolder | SyncMethod::GitHubGist
            )
        {
            self.auto_sync_due_at = Some(Instant::now() + Duration::from_secs(4));
        }
    }

    fn persist_settings(&mut self, ctx: &egui::Context, reapply_theme: bool) {
        save_settings_to_disk(&self.settings_path, &self.settings);
        if let Ok(mut state) = self.shared.lock() {
            state.notifications_enabled = self.settings.notifications_enabled;
            state.morning_digest_enabled = self.settings.morning_digest_enabled;
            state.morning_digest_hour = self.settings.morning_digest_hour;
            state.last_digest_date = self.settings.last_digest_date.clone();
            state.settings_snapshot = self.settings.clone();
            state.settings_version += 1;
            self.seen_settings_version = state.settings_version;
        }
        if reapply_theme {
            self.palette = M3Palette::from_config(self.settings.dark_mode, self.settings.accent);
            self.palette.apply(ctx, self.settings.font_scale);
        }
    }

    fn update_settings(&mut self, ctx: &egui::Context, f: impl FnOnce(&mut UiSettings)) {
        let prev_dark = self.settings.dark_mode;
        let prev_accent = self.settings.accent;
        let prev_scale = self.settings.font_scale;
        f(&mut self.settings);
        let reapply = prev_dark != self.settings.dark_mode
            || prev_accent != self.settings.accent
            || (prev_scale - self.settings.font_scale).abs() > 0.001;
        self.persist_settings(ctx, reapply);
    }

    fn toggle_mini_mode(&mut self, ctx: &egui::Context) {
        let next = !self.settings.mini_mode;
        self.settings.mini_mode = next;
        self.show_settings = false;
        self.dragging_task_id = None;
        self.persist_settings(ctx, false);

        let hwnd = self
            .shared
            .lock()
            .map(|s| s.hwnd.load(Ordering::Relaxed))
            .unwrap_or(0);
        win_util::set_always_on_top(hwnd, next);
        if next {
            win_util::set_window_size(hwnd, 320.0, 290.0, ctx.pixels_per_point());
        } else {
            win_util::set_window_size(hwnd, 560.0, 740.0, ctx.pixels_per_point());
        }
    }

    fn sync_autostart(&mut self, enabled: bool, start_minimized: bool) -> bool {
        let Some(launcher) = build_auto_launcher(self.auto_launch_path.as_deref(), start_minimized)
        else {
            return false;
        };
        let res = if enabled {
            launcher.enable()
        } else {
            launcher.disable()
        };
        if res.is_ok() {
            self.autostart_enabled = enabled;
            true
        } else {
            false
        }
    }

    fn show_toast(&mut self, message: impl Into<String>, undo_task: Option<(usize, Task)>) {
        self.toast = Some(Toast {
            message: message.into(),
            expires_at: Instant::now() + Duration::from_secs(5),
            undo_task,
        });
    }

    fn begin_edit(&mut self, task: &Task) {
        self.editing_id = Some(task.id);
        self.editing_text = task.text.clone();
        self.editing_due = task.due_at.clone().unwrap_or_default();
        self.editing_priority = task.priority;
        self.editing_category = if task.has_tag() {
            task.category.clone()
        } else {
            String::new()
        };
        self.editing_recurrence = task.recurrence;
        self.editing_notes = task.notes.clone();
        self.editing_error = None;
    }

    fn cancel_edit(&mut self) {
        self.editing_id = None;
        self.editing_error = None;
    }

    fn add_task(&mut self, now: NaiveDateTime) {
        let raw_text = self.new_task_text.trim().to_string();
        if raw_text.is_empty() {
            return;
        }

        // Manual due input wins; otherwise try natural-language due parsing!
        let (clean_text, due_at) = if self.new_due_text.trim().is_empty() {
            extract_natural_due(&raw_text, now)
        } else {
            match parse_optional_due(&self.new_due_text) {
                Ok(val) => (raw_text, val),
                Err(msg) => {
                    self.input_error = Some(msg);
                    return;
                }
            }
        };
        self.input_error = None;

        let task = Task {
            id: next_id(),
            text: clean_text.clone(),
            completed: false,
            due_at: due_at.clone(),
            notified: false,
            priority: self.new_priority,
            category: self.new_category.clone(),
            recurrence: self.new_recurrence,
            notes: self.new_notes.trim().to_string(),
            subtasks: Vec::new(),
            images: Vec::new(),
            links: Vec::new(),
            updated_at: now_epoch_ms(),
        };

        self.tasks.insert(0, task);
        self.persist_tasks();

        self.new_task_text.clear();
        self.new_due_text.clear();
        self.new_notes.clear();
        self.new_recurrence = Recurrence::None;
        self.show_composer_notes = false;
        self.picker.open = false;
        self.show_composer = false;

        if self.settings.notifications_enabled {
            let body = match &due_at {
                Some(due) => format!("{clean_text} (due {})", format_friendly_due(due, now)),
                None => clean_text,
            };
            send_notification("Task added", &body);
        } else if let Some(ref due) = due_at {
            self.show_toast(
                format!("Scheduled for {}", format_friendly_due(due, now)),
                None,
            );
        }
    }

    fn toggle_task(&mut self, ctx: &egui::Context, id: u128, checked: bool, now: NaiveDateTime) {
        let mut spawned = None;
        let mut toast_msg = None;
        let mut newly_completed = false;

        if let Some(task) = self.tasks.iter_mut().find(|t| t.id == id) {
            let was_completed = task.completed;
            task.completed = checked;
            task.updated_at = now_epoch_ms();
            if !was_completed && checked {
                newly_completed = true;
                if let Some((next_t, msg)) = spawn_recurrence_if_needed(task, now) {
                    spawned = Some(next_t);
                    toast_msg = Some(msg);
                }
            }
        }

        if let Some(next_t) = spawned {
            self.tasks.insert(0, next_t);
        }
        self.persist_tasks();

        if newly_completed {
            self.settings.record_completion(now.date());
            self.persist_settings(ctx, false);
        }
        if let Some(msg) = toast_msg {
            self.show_toast(msg, None);
        }
    }

    fn reorder_task(&mut self, drag_id: u128, before_id: Option<u128>) {
        let Some(src_idx) = self.tasks.iter().position(|t| t.id == drag_id) else {
            return;
        };
        let task = self.tasks.remove(src_idx);
        let insert_idx = if let Some(bid) = before_id.filter(|&b| b != drag_id) {
            self.tasks
                .iter()
                .position(|t| t.id == bid)
                .unwrap_or(self.tasks.len())
        } else {
            self.tasks.len()
        };
        self.tasks.insert(insert_idx.min(self.tasks.len()), task);
        self.persist_tasks();
    }

    fn flush_notepad_save(&mut self) {
        if self.notepad_dirty_at.take().is_some() {
            if let Some(id) = self.current_task_id {
                if let Some(task) = self.tasks.iter_mut().find(|t| t.id == id) {
                    if task.notes != self.notepad_text {
                        task.notes = self.notepad_text.clone();
                        task.updated_at = now_epoch_ms();
                        self.persist_tasks();
                    }
                }
            }
        }
    }

    fn open_in_current_tab(&mut self, id: u128) {
        self.flush_notepad_save();
        if self.editing_id.is_some_and(|eid| eid != id) {
            self.cancel_edit();
        }
        self.current_task_id = Some(id);
        self.notepad_text = self
            .tasks
            .iter()
            .find(|t| t.id == id)
            .map(|t| t.notes.clone())
            .unwrap_or_default();
        self.notepad_dirty_at = None;
        self.notepad_preview = false;
        self.notepad_cursor = None;
        self.notepad_pending_cursor = None;
        self.current_subtask_draft.clear();
        self.show_add_link = false;
        self.new_link_url.clear();
        self.new_link_title.clear();
        self.new_link_error = None;
        self.active_tab = AppTab::CurrentTask;
    }

    fn attach_image_from_path(&mut self, task_id: u128, src: &std::path::Path) {
        let img_id = next_id();
        match copy_image_into_attachments(src, task_id, img_id) {
            Ok(img) => {
                if let Some(task) = self.tasks.iter_mut().find(|t| t.id == task_id) {
                    task.images.push(img);
                    task.updated_at = now_epoch_ms();
                }
                self.persist_tasks();
                self.show_toast("Image attached", None);
            }
            Err(err) => self.show_toast(err, None),
        }
    }

    fn delete_task(&mut self, id: u128) {
        if let Some(pos) = self.tasks.iter().position(|t| t.id == id) {
            let removed = self.tasks.remove(pos);
            if self.editing_id == Some(id) {
                self.cancel_edit();
            }
            if self.current_task_id == Some(id) {
                self.current_task_id = None;
                self.current_subtask_draft.clear();
                if self.active_tab == AppTab::CurrentTask {
                    self.active_tab = AppTab::Tasks;
                }
            }
            self.expanded_subtasks.remove(&id);
            self.settings.sync.record_deletion(id, now_epoch_ms());
            save_settings_to_disk(&self.settings_path, &self.settings);
            if let Ok(mut st) = self.shared.lock() {
                st.settings_snapshot.sync.deleted_tombstones =
                    self.settings.sync.deleted_tombstones.clone();
            }
            self.persist_tasks();
            self.show_toast("Task deleted", Some((pos, removed)));
        }
    }

    fn clear_completed(&mut self) {
        let editing_removed = self
            .editing_id
            .is_some_and(|eid| self.tasks.iter().any(|t| t.id == eid && t.completed));
        let before = self.tasks.len();
        self.tasks.retain(|t| !t.completed);
        let removed_count = before - self.tasks.len();
        if removed_count > 0 {
            if editing_removed {
                self.cancel_edit();
            }
            let del_ts = now_epoch_ms();
            // Record tombstones for removed tasks before persisting
            let old_ids: Vec<u128> = self
                .shared
                .lock()
                .map(|s| {
                    s.tasks
                        .iter()
                        .filter(|t| t.completed)
                        .map(|t| t.id)
                        .collect()
                })
                .unwrap_or_default();
            for id in old_ids {
                self.settings.sync.record_deletion(id, del_ts);
            }
            save_settings_to_disk(&self.settings_path, &self.settings);
            if let Ok(mut st) = self.shared.lock() {
                st.settings_snapshot.sync.deleted_tombstones =
                    self.settings.sync.deleted_tombstones.clone();
            }
            self.persist_tasks();
            self.show_toast(
                format!(
                    "Cleared {removed_count} done task{}",
                    if removed_count == 1 { "" } else { "s" }
                ),
                None,
            );
        }
    }

    fn tick_focus_timer(&mut self) {
        if !self.timer_running {
            self.timer_last_tick = None;
            return;
        }
        let now = Instant::now();
        if let Some(last) = self.timer_last_tick {
            self.timer_elapsed_secs += (now - last).as_secs_f64();
        }
        self.timer_last_tick = Some(now);

        if let Some(target) = self.timer_countdown_secs {
            if self.timer_elapsed_secs >= target as f64 {
                self.timer_elapsed_secs = target as f64;
                self.timer_running = false;
                self.timer_last_tick = None;
                self.timer_done = true;
                let title = self
                    .timer_task_id
                    .and_then(|tid| self.tasks.iter().find(|t| t.id == tid))
                    .map(|t| t.text.clone())
                    .unwrap_or_else(|| "Current task".to_string());
                if self.settings.notifications_enabled {
                    send_notification("Focus timer done!", &title);
                }
                self.show_toast(format!("Timer finished: {title}"), None);
            }
        }
    }

    fn timer_display_text(&self) -> String {
        let secs = match self.timer_countdown_secs {
            Some(target) => (target as f64 - self.timer_elapsed_secs).max(0.0).ceil() as u64,
            None => self.timer_elapsed_secs.floor() as u64,
        };
        let h = secs / 3600;
        let m = (secs % 3600) / 60;
        let s = secs % 60;
        if h > 0 {
            format!("{h}:{m:02}:{s:02}")
        } else {
            format!("{m:02}:{s:02}")
        }
    }
}

impl Drop for TodoApp {
    fn drop(&mut self) {
        self.flush_notepad_save();
        self.stop_bg.store(true, Ordering::Relaxed);
    }
}

// ============================================================================
// Main UI Render Loop
// ============================================================================

impl eframe::App for TodoApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.sync_from_background();
        self.notepad_assets.poll_yt_results(ctx);
        self.tick_focus_timer();

        // Auto-save Ongoing notepad shortly after typing stops
        if let Some(dirty_at) = self.notepad_dirty_at {
            if dirty_at.elapsed() >= Duration::from_millis(450) {
                self.flush_notepad_save();
            }
        }

        // Keep cached Win32 HWND valid for tray show/hide/quit.
        if let Ok(s) = self.shared.lock() {
            if s.hwnd.load(Ordering::Relaxed) == 0 {
                if let Ok(wh) = frame.window_handle() {
                    if let RawWindowHandle::Win32(h) = wh.as_raw() {
                        s.hwnd.store(h.hwnd.get(), Ordering::Relaxed);
                    }
                }
            }
        }

        let (quit_requested, cached_hwnd) = self
            .shared
            .lock()
            .map(|s| (s.quit_requested, s.hwnd.load(Ordering::Relaxed)))
            .unwrap_or((false, 0));

        if quit_requested {
            self._tray_icon = None;
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }

        if self.pending_hide_on_start {
            self.pending_hide_on_start = false;
            win_util::hide_to_tray(cached_hwnd);
        }

        if ctx.input(|i| i.viewport().close_requested()) {
            if self.settings.close_to_tray && self._tray_icon.is_some() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                win_util::hide_to_tray(cached_hwnd);
            }
        }

        // Shortcuts: Ctrl+K/F focuses Search, Ctrl+M toggles Mini Widget mode
        let (focus_search, toggle_mini) = ctx.input(|i| {
            (
                i.modifiers.ctrl && (i.key_pressed(Key::K) || i.key_pressed(Key::F)),
                i.modifiers.ctrl && i.key_pressed(Key::M),
            )
        });
        if toggle_mini {
            self.toggle_mini_mode(ctx);
        }
        if focus_search && !self.settings.mini_mode {
            self.show_settings = false;
            self.active_tab = AppTab::Tasks;
            self.show_search = true;
            self.search_focus_requested = true;
        }

        // Smooth cat animation tick while visible (~12 fps — super light CPU)
        ctx.request_repaint_after(Duration::from_millis(85));
        let time = ctx.input(|i| i.time);

        if let Some(ref toast) = self.toast {
            if Instant::now() >= toast.expires_at {
                self.toast = None;
            }
        }

        // Auto-sync on startup or after debounced task changes
        if self.auto_sync_startup_pending {
            self.auto_sync_startup_pending = false;
            self.trigger_sync(ctx);
        }
        if let Some(due_at) = self.auto_sync_due_at {
            if Instant::now() >= due_at && !self.sync_in_flight {
                self.auto_sync_due_at = None;
                self.trigger_sync(ctx);
            }
        }

        let p = self.palette;
        let now = Local::now().naive_local();

        let mut total = 0usize;
        let mut completed = 0usize;
        let mut overdue_count = 0usize;
        let mut has_tags = self.category_filter.is_some() || !self.settings.custom_tags.is_empty();
        for t in &self.tasks {
            total += 1;
            if t.completed {
                completed += 1;
            } else if is_task_overdue(t, now) {
                overdue_count += 1;
            }
            if t.has_tag() {
                has_tags = true;
            }
        }
        let active = total - completed;
        let header_mood = if total > 0 && active == 0 {
            CatMood::Happy
        } else if overdue_count > 0 {
            CatMood::Hurry
        } else {
            CatMood::Sleep
        };

        // Compact Always-On-Top Mini Widget Mode
        if self.settings.mini_mode {
            self.render_mini_widget(ctx, now, header_mood, active, overdue_count, &p, time);
            return;
        }

        // Footer panel + Undo Toast
        egui::TopBottomPanel::bottom("footer")
            .frame(
                Frame::NONE
                    .fill(p.surface)
                    .inner_margin(Margin::symmetric(20, 8)),
            )
            .show_separator_line(false)
            .show(ctx, |ui| {
                if let Some(toast) = self.toast.clone() {
                    let accent_fg = M3Palette::from_config(true, self.settings.accent).primary;
                    Frame::NONE
                        .fill(if p.dark {
                            p.surface_container_high
                        } else {
                            Color32::from_rgb(38, 41, 46)
                        })
                        .corner_radius(CornerRadius::same(14))
                        .shadow(p.card_shadow(true))
                        .inner_margin(Margin::symmetric(14, 9))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(semibold_text(&toast.message, 12.5, Color32::WHITE));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if let Some((idx, mut restored)) = toast.undo_task {
                                        let undo_btn = egui::Button::new(semibold_text(
                                            "Undo",
                                            12.5,
                                            accent_fg,
                                        ))
                                        .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 28))
                                        .stroke(Stroke::NONE)
                                        .corner_radius(CornerRadius::same(10));
                                        if ui
                                            .add(undo_btn)
                                            .on_hover_cursor(CursorIcon::PointingHand)
                                            .clicked()
                                        {
                                            restored.updated_at = now_epoch_ms();
                                            let rid = restored.id;
                                            let at = idx.min(self.tasks.len());
                                            self.tasks.insert(at, restored);
                                            self.settings.sync.clear_deletion(rid);
                                            save_settings_to_disk(
                                                &self.settings_path,
                                                &self.settings,
                                            );
                                            if let Ok(mut st) = self.shared.lock() {
                                                st.settings_snapshot.sync.deleted_tombstones =
                                                    self.settings.sync.deleted_tombstones.clone();
                                            }
                                            self.persist_tasks();
                                            self.toast = None;
                                        }
                                    }
                                });
                            });
                        });
                    ui.add_space(6.0);
                }

                ui.horizontal(|ui| {
                    let status = if overdue_count > 0 {
                        format!("{overdue_count} hurry  ·  Ctrl+Shift+Space quick add")
                    } else {
                        "Ctrl+Shift+Space quick add  ·  Ctrl+M mini  ·  Ctrl+K search".to_string()
                    };
                    let color = if overdue_count > 0 { p.error } else { p.muted };
                    ui.label(RichText::new(status).size(11.0).color(color));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(now.format("%a, %b %e").to_string())
                                .size(11.0)
                                .color(p.muted),
                        );
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(p.surface).inner_margin(Margin {
                left: 20,
                right: 20,
                top: 16,
                bottom: 4,
            }))
            .show(ctx, |ui| {
                // Header with animated 2D cat mascot + streak badge + mini/theme/settings buttons
                ui.horizontal(|ui| {
                    let (logo_rect, _) =
                        ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
                    paint_brand_cat_badge(ui.painter(), logo_rect, header_mood, &p, time);

                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.horizontal(|ui| {
                            ui.label(bold_text("Tasks", 22.0, p.on_surface));
                            let wk = self.settings.completed_this_week(now.date());
                            if self.settings.streak_days > 0 || wk > 0 {
                                pill_badge(
                                    ui,
                                    &format!("{}d streak · {} wk", self.settings.streak_days, wk),
                                    p.success_container,
                                    p.success,
                                );
                            }
                        });
                        let subtitle = if total == 0 {
                            "Meow! Add a task to start".to_string()
                        } else if active == 0 {
                            "Purrfect — all tasks sleeping!".to_string()
                        } else if overdue_count > 0 {
                            format!("{overdue_count} hurry  ·  {active} active  ·  {completed} sleeping")
                        } else {
                            format!("{active} active  ·  {completed} sleeping")
                        };
                        ui.label(
                            RichText::new(subtitle)
                                .size(12.0)
                                .color(if overdue_count > 0 {
                                    p.error
                                } else {
                                    p.on_surface_variant
                                }),
                        );
                    });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(
                            ui,
                            Icon::Settings,
                            32.0,
                            if self.show_settings {
                                p.primary
                            } else {
                                p.on_surface_variant
                            },
                            p.surface_container,
                            p.surface,
                            "Settings",
                        )
                        .clicked()
                        {
                            self.show_settings = !self.show_settings;
                        }

                        if icon_button(
                            ui,
                            if self.settings.dark_mode {
                                Icon::Sun
                            } else {
                                Icon::Moon
                            },
                            32.0,
                            p.on_surface_variant,
                            p.surface_container,
                            p.surface,
                            if self.settings.dark_mode {
                                "Switch to Light mode"
                            } else {
                                "Switch to Dark mode"
                            },
                        )
                        .clicked()
                        {
                            let next = !self.settings.dark_mode;
                            self.update_settings(ctx, |s| s.dark_mode = next);
                        }

                        if icon_button(
                            ui,
                            Icon::Pin,
                            32.0,
                            p.on_surface_variant,
                            p.surface_container,
                            p.surface,
                            "Mini always-on-top widget (Ctrl+M)",
                        )
                        .clicked()
                        {
                            self.toggle_mini_mode(ctx);
                        }
                    });
                });

                // Thin completion progress bar
                ui.add_space(9.0);
                let progress = if total == 0 {
                    0.0_f32
                } else {
                    completed as f32 / total as f32
                };
                let (bar_rect, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 5.0), Sense::hover());
                ui.painter()
                    .rect_filled(bar_rect, CornerRadius::same(3), p.surface_container);
                if progress > 0.0 {
                    let fill_w = (bar_rect.width() * progress).max(6.0);
                    ui.painter().rect_filled(
                        Rect::from_min_size(bar_rect.min, Vec2::new(fill_w, bar_rect.height())),
                        CornerRadius::same(3),
                        if active == 0 { p.success } else { p.primary },
                    );
                }

                ui.add_space(10.0);

                if self.show_settings {
                    if ctx.input(|i| i.key_pressed(Key::Escape)) {
                        self.show_settings = false;
                        self.pending_import = None;
                        return;
                    }
                    egui::ScrollArea::vertical()
                        .id_salt("settings_page_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            self.render_settings_card(ui, ctx, &p);
                            ui.add_space(16.0);
                        });
                    return;
                }

                // Workspace tabs: Tasks | Ongoing + right-aligned Add Task (+) icon button
                let has_current = self
                    .current_task_id
                    .is_some_and(|cid| self.tasks.iter().any(|t| t.id == cid));
                ui.horizontal(|ui| {
                    Frame::NONE
                        .fill(p.surface_container_low)
                        .corner_radius(CornerRadius::same(14))
                        .inner_margin(Margin::same(3))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 3.0;
                                let tabs = [
                                    (AppTab::Tasks, "Tasks".to_string()),
                                    (
                                        AppTab::CurrentTask,
                                        if self.timer_running {
                                            format!("Ongoing · {}", self.timer_display_text())
                                        } else if has_current {
                                            "Ongoing •".to_string()
                                        } else {
                                            "Ongoing".to_string()
                                        },
                                    ),
                                ];
                                for (tab, label) in tabs {
                                    let selected = self.active_tab == tab;
                                    let (bg, fg, border) = if selected {
                                        (
                                            p.surface_container_lowest,
                                            p.on_surface,
                                            Stroke::new(0.8_f32, p.outline_variant),
                                        )
                                    } else {
                                        (Color32::TRANSPARENT, p.on_surface_variant, Stroke::NONE)
                                    };
                                    let btn = egui::Button::new(semibold_text(&label, 12.2, fg))
                                        .fill(bg)
                                        .stroke(border)
                                        .corner_radius(CornerRadius::same(11))
                                        .min_size(Vec2::new(88.0, 26.0));
                                    if ui
                                        .add(btn)
                                        .on_hover_cursor(CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        if tab == AppTab::Tasks {
                                            self.flush_notepad_save();
                                        }
                                        self.active_tab = tab;
                                    }
                                }
                            });
                        });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;

                        let add_lbl = if self.show_composer {
                            "Close"
                        } else {
                            "Add task"
                        };
                        let (add_bg, add_fg) = if self.show_composer {
                            (p.primary_container, p.on_primary_container)
                        } else {
                            (p.primary, p.on_primary)
                        };
                        let add_btn = egui::Button::new(semibold_text(add_lbl, 12.2, add_fg))
                            .fill(add_bg)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(14))
                            .min_size(Vec2::new(76.0, 30.0));
                        if ui
                            .add(add_btn)
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text(if self.show_composer {
                                "Close add task menu (Esc)"
                            } else {
                                "Add task (Ctrl+Shift+Space)"
                            })
                            .clicked()
                        {
                            self.show_composer = !self.show_composer;
                            if self.show_composer {
                                self.active_tab = AppTab::Tasks;
                                self.composer_focus_requested = true;
                            } else {
                                self.input_error = None;
                                self.picker.open = false;
                            }
                        }

                        if self.active_tab == AppTab::Tasks {
                            let search_active = self.show_search
                                || !self.search_query.is_empty()
                                || self.sort_order != SortOrder::Manual;
                            if icon_button(
                                ui,
                                Icon::Search,
                                30.0,
                                if search_active {
                                    p.primary
                                } else {
                                    p.on_surface_variant
                                },
                                p.surface_container,
                                p.surface,
                                "Search & sort (Ctrl+K)",
                            )
                            .clicked()
                            {
                                self.show_search = !self.show_search;
                                if self.show_search {
                                    self.search_focus_requested = true;
                                }
                            }
                        }
                    });
                });

                ui.add_space(10.0);

                if self.active_tab == AppTab::CurrentTask {
                    self.render_current_task_view(ui, ctx, now, &p, time);
                    return;
                }

                if self.show_composer {
                    if ctx.input(|i| i.key_pressed(Key::Escape)) {
                        self.show_composer = false;
                        self.input_error = None;
                        self.picker.open = false;
                    } else {
                        self.render_composer_card(ui, now, &p);

                        if let Some(ref err) = self.input_error {
                            ui.add_space(7.0);
                            Frame::NONE
                                .fill(p.error_container)
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(Margin::symmetric(12, 7))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.label(semibold_text(err, 12.0, p.on_error_container));
                                });
                        }

                        ui.add_space(10.0);
                    }
                }

                // Search + Sort row (shown when Search icon is opened or Ctrl+K)
                if self.show_search {
                    if ctx.input(|i| i.key_pressed(Key::Escape)) {
                        self.show_search = false;
                    } else {
                        ui.horizontal(|ui| {
                            let sort_w = 108.0_f32;
                            let search_w = (ui.available_width() - sort_w - 8.0).max(120.0);

                            Frame::NONE
                                .fill(p.surface_container_lowest)
                                .corner_radius(CornerRadius::same(14))
                                .stroke(Stroke::new(1.0_f32, p.outline_variant))
                                .inner_margin(Margin::symmetric(10, 5))
                                .show(ui, |ui| {
                                    ui.set_width((search_w - 20.0).max(80.0));
                                    ui.horizontal(|ui| {
                                        let (ic_rect, _) =
                                            ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                                        paint_icon(
                                            ui.painter(),
                                            Icon::Search,
                                            ic_rect.center(),
                                            p.muted,
                                            p.surface_container_lowest,
                                        );
                                        let clear_space = if self.search_query.is_empty() {
                                            0.0
                                        } else {
                                            24.0
                                        };
                                        let search_resp = ui.add(
                                            egui::TextEdit::singleline(&mut self.search_query)
                                                .hint_text(
                                                    RichText::new("Search tasks... (Ctrl+K)")
                                                        .color(p.muted),
                                                )
                                                .font(FontId::new(13.0, FontFamily::Proportional))
                                                .desired_width(
                                                    (ui.available_width() - clear_space).max(60.0),
                                                )
                                                .frame(false),
                                        );
                                        if self.search_focus_requested {
                                            self.search_focus_requested = false;
                                            search_resp.request_focus();
                                        }
                                        if !self.search_query.is_empty()
                                            && icon_button(
                                                ui,
                                                Icon::Close,
                                                20.0,
                                                p.muted,
                                                p.surface_container,
                                                p.surface_container_lowest,
                                                "Clear search",
                                            )
                                            .clicked()
                                        {
                                            self.search_query.clear();
                                        }
                                    });
                                });

                            egui::ComboBox::from_id_salt("sort_order")
                                .width(sort_w)
                                .selected_text(semibold_text(
                                    self.sort_order.label(),
                                    12.0,
                                    p.on_surface,
                                ))
                                .show_ui(ui, |ui| {
                                    for opt in [
                                        SortOrder::Manual,
                                        SortOrder::DueSoon,
                                        SortOrder::PriorityHigh,
                                        SortOrder::Newest,
                                    ] {
                                        ui.selectable_value(&mut self.sort_order, opt, opt.label());
                                    }
                                });
                        });
                        ui.add_space(8.0);
                    }
                }
                let show_tag_chips = has_tags && !self.settings.custom_tags.is_empty();
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 5.0);

                    Frame::NONE
                        .fill(p.surface_container_low)
                        .corner_radius(CornerRadius::same(14))
                        .inner_margin(Margin::same(2))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                segmented_tab(
                                    ui,
                                    &mut self.filter,
                                    Filter::All,
                                    &format!("All {total}"),
                                    &p,
                                );
                                segmented_tab(
                                    ui,
                                    &mut self.filter,
                                    Filter::Active,
                                    &format!("Active {active}"),
                                    &p,
                                );
                                segmented_tab(
                                    ui,
                                    &mut self.filter,
                                    Filter::Completed,
                                    &format!("Done {completed}"),
                                    &p,
                                );
                            });
                        });

                    if show_tag_chips {
                        let (sep_rect, _) =
                            ui.allocate_exact_size(Vec2::new(1.0, 16.0), Sense::hover());
                        ui.painter().line_segment(
                            [sep_rect.center_top(), sep_rect.center_bottom()],
                            Stroke::new(1.0_f32, p.outline_variant),
                        );

                        let all_selected = self.category_filter.is_none();
                        if tiny_chip(
                            ui,
                            "All tags",
                            if all_selected {
                                p.primary_container
                            } else {
                                p.surface_container_lowest
                            },
                            if all_selected {
                                p.on_primary_container
                            } else {
                                p.on_surface_variant
                            },
                            if all_selected {
                                Stroke::NONE
                            } else {
                                Stroke::new(1.0_f32, p.outline_variant)
                            },
                        )
                        .clicked()
                        {
                            self.category_filter = None;
                        }
                        let tags_copy = self.settings.custom_tags.clone();
                        for tag in tags_copy {
                            let selected = self
                                .category_filter
                                .as_deref()
                                .is_some_and(|c| c.eq_ignore_ascii_case(&tag.name));
                            let (c_bg, c_fg) = p.tag_colors_by_index(tag.color_index);
                            let (bg, fg, border) = if selected {
                                (c_bg, c_fg, Stroke::new(1.2_f32, c_fg))
                            } else {
                                (
                                    p.surface_container_lowest,
                                    p.on_surface_variant,
                                    Stroke::new(1.0_f32, p.outline_variant),
                                )
                            };
                            if tiny_chip(ui, &tag.name, bg, fg, border).clicked() {
                                self.category_filter = if selected { None } else { Some(tag.name) };
                            }
                        }
                    }

                    if completed > 0 {
                        let clear_btn = egui::Button::new(semibold_text(
                            "Clear done",
                            11.5,
                            p.error,
                        ))
                        .fill(Color32::TRANSPARENT)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(12))
                        .min_size(Vec2::new(0.0, 22.0));
                        let clicked = if show_tag_chips {
                            ui.add(clear_btn)
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .clicked()
                        } else {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.add(clear_btn)
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .clicked()
                            })
                            .inner
                        };
                        if clicked {
                            self.clear_completed();
                        }
                    }
                });

                ui.add_space(9.0);

                let query_lower = self.search_query.trim().to_lowercase();
                self.render_task_list(ui, ctx, now, total, &query_lower, &p, time);
            });
    }
}

// ============================================================================
// Always-On-Top Mini Widget Mode
// ============================================================================

impl TodoApp {
    fn render_mini_widget(
        &mut self,
        ctx: &egui::Context,
        now: NaiveDateTime,
        mood: CatMood,
        active: usize,
        overdue: usize,
        p: &M3Palette,
        time: f64,
    ) {
        let mut toggle_req = None;
        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(p.surface).inner_margin(Margin::same(12)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (cat_r, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
                    paint_brand_cat_badge(ui.painter(), cat_r, mood, p, time);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(bold_text("Tasks", 14.5, p.on_surface));
                        let sub = if overdue > 0 {
                            format!("{overdue} hurry · {active} active")
                        } else if active == 0 {
                            "All happy!".to_string()
                        } else {
                            format!("{active} active")
                        };
                        ui.label(
                            RichText::new(sub)
                                .size(11.0)
                                .color(if overdue > 0 { p.error } else { p.muted }),
                        );
                    });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(
                            ui,
                            Icon::Expand,
                            26.0,
                            p.on_surface_variant,
                            p.surface_container,
                            p.surface,
                            "Expand full app (Ctrl+M)",
                        )
                        .clicked()
                        {
                            self.toggle_mini_mode(ctx);
                        }
                    });
                });

                ui.add_space(8.0);
                // Top 3 active tasks (overdue/high first)
                let mut indices: Vec<usize> = self
                    .tasks
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| !t.completed)
                    .map(|(i, _)| i)
                    .collect();
                indices.sort_by(|&a, &b| {
                    let ta = &self.tasks[a];
                    let tb = &self.tasks[b];
                    is_task_overdue(tb, now)
                        .cmp(&is_task_overdue(ta, now))
                        .then_with(|| tb.priority.cmp(&ta.priority))
                });
                indices.truncate(3);

                if indices.is_empty() {
                    Frame::NONE
                        .fill(p.surface_container_lowest)
                        .corner_radius(CornerRadius::same(14))
                        .inner_margin(Margin::symmetric(12, 16))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.vertical_centered(|ui| {
                                ui.label(semibold_text("All tasks done!", 12.5, p.success));
                            });
                        });
                } else {
                    for idx in indices {
                        let task = &self.tasks[idx];
                        let is_od = is_task_overdue(task, now);
                        let m = if is_od || task.priority == Priority::High {
                            CatMood::Hurry
                        } else {
                            CatMood::Sleep
                        };
                        Frame::NONE
                            .fill(p.surface_container_lowest)
                            .corner_radius(CornerRadius::same(12))
                            .stroke(Stroke::new(
                                1.0_f32,
                                if is_od { p.error } else { p.outline_variant },
                            ))
                            .inner_margin(Margin::symmetric(9, 7))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    let mut checked = task.completed;
                                    if cat_status_button(ui, &mut checked, m, p, 26.0, time)
                                        .changed()
                                    {
                                        toggle_req = Some((task.id, checked));
                                    }
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 1.0;
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&task.text)
                                                    .size(12.5)
                                                    .color(p.on_surface),
                                            )
                                            .wrap(),
                                        );
                                        if let Some(ref d) = task.due_at {
                                            ui.label(
                                                RichText::new(format_friendly_due(d, now))
                                                    .size(10.5)
                                                    .color(if is_od { p.error } else { p.muted }),
                                            );
                                        }
                                    });
                                });
                            });
                        ui.add_space(5.0);
                    }
                }
            });

        if let Some((id, checked)) = toggle_req {
            self.toggle_task(ctx, id, checked, now);
        }
    }
}

// ============================================================================
// Settings & Composer Sections
// ============================================================================

impl TodoApp {
    fn render_settings_card(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: &M3Palette) {
        // Page Header
        ui.horizontal(|ui| {
            if tiny_chip(
                ui,
                "← Back",
                p.surface_container_low,
                p.on_surface_variant,
                Stroke::new(1.0_f32, p.outline_variant),
            )
            .clicked()
            {
                self.show_settings = false;
                self.pending_import = None;
            }
            ui.add_space(4.0);
            ui.label(bold_text("Settings", 19.0, p.on_surface));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                pill_badge(ui, "v0.8.0", p.surface_container, p.on_surface_variant);
            });
        });
        ui.add_space(10.0);

        let card_frame = |ui: &mut egui::Ui, title: &str, body: &mut dyn FnMut(&mut egui::Ui)| {
            Frame::NONE
                .fill(p.surface_container_lowest)
                .corner_radius(CornerRadius::same(16))
                .stroke(Stroke::new(1.0_f32, p.outline_variant))
                .shadow(p.card_shadow(false))
                .inner_margin(Margin::same(14))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(semibold_text(title, 13.0, p.on_surface));
                    ui.add_space(7.0);
                    body(ui);
                });
            ui.add_space(9.0);
        };

        // 1. Appearance
        card_frame(ui, "Appearance", &mut |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Accent").size(12.0).color(p.on_surface_variant));
                for accent in AccentColor::ALL {
                    let color = M3Palette::accent_swatch(accent);
                    let selected = self.settings.accent == accent;
                    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
                    if selected {
                        ui.painter().circle_stroke(
                            rect.center(),
                            10.5,
                            Stroke::new(2.0_f32, p.on_surface),
                        );
                    }
                    ui.painter().circle_filled(
                        rect.center(),
                        if selected { 7.5 } else { 8.5 },
                        color,
                    );
                    if resp
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(accent.label())
                        .clicked()
                    {
                        self.update_settings(ctx, |s| s.accent = accent);
                    }
                }
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Text size").size(12.0).color(p.on_surface_variant));
                let mut fs = self.settings.font_scale;
                if ui
                    .add(
                        egui::Slider::new(&mut fs, 0.85..=1.25)
                            .fixed_decimals(2)
                            .suffix("x"),
                    )
                    .changed()
                {
                    self.update_settings(ctx, |s| s.font_scale = fs);
                }
                let mut compact = self.settings.compact_mode;
                if ui.checkbox(&mut compact, "Compact list").changed() {
                    self.update_settings(ctx, |s| s.compact_mode = compact);
                }
            });
        });

        // 2. Behavior & Notifications
        card_frame(ui, "Behavior & Notifications", &mut |ui| {
            ui.horizontal_wrapped(|ui| {
                let mut startup = self.autostart_enabled;
                if ui.checkbox(&mut startup, "Launch at startup").changed() {
                    let start_min = self.settings.start_minimized;
                    self.sync_autostart(startup, start_min);
                }
                let mut start_min = self.settings.start_minimized;
                if ui.checkbox(&mut start_min, "Start minimized").changed() {
                    self.update_settings(ctx, |s| s.start_minimized = start_min);
                    if self.autostart_enabled {
                        self.sync_autostart(true, start_min);
                    }
                }
                let mut close_tray = self.settings.close_to_tray;
                if ui.checkbox(&mut close_tray, "Close to tray").changed() {
                    self.update_settings(ctx, |s| s.close_to_tray = close_tray);
                }
            });
            ui.add_space(5.0);
            ui.horizontal_wrapped(|ui| {
                let mut notif = self.settings.notifications_enabled;
                if ui.checkbox(&mut notif, "Notifications").changed() {
                    self.update_settings(ctx, |s| s.notifications_enabled = notif);
                }
                let mut digest = self.settings.morning_digest_enabled;
                if ui.checkbox(&mut digest, "Morning digest").changed() {
                    self.update_settings(ctx, |s| s.morning_digest_enabled = digest);
                }
                if self.settings.morning_digest_enabled {
                    let mut hr = self.settings.morning_digest_hour;
                    if ui
                        .add(egui::DragValue::new(&mut hr).range(0..=23).suffix(":00"))
                        .changed()
                    {
                        self.update_settings(ctx, |s| s.morning_digest_hour = hr);
                    }
                }
                if assist_chip(ui, "Test notification", p).clicked() {
                    send_notification("Tasks", "Meow! Branded cat notifications work!");
                    self.show_toast("Test notification sent", None);
                }
            });
        });

        // 3. Custom Tags
        card_frame(ui, "Custom tags", &mut |ui| {
            ui.horizontal_wrapped(|ui| {
                let mut remove_tag: Option<usize> = None;
                for (i, tag) in self.settings.custom_tags.iter().enumerate() {
                    let (bg, fg) = p.tag_colors_by_index(tag.color_index);
                    if tiny_chip(ui, &format!("{} ×", tag.name), bg, fg, Stroke::NONE)
                        .on_hover_text("Remove tag")
                        .clicked()
                    {
                        remove_tag = Some(i);
                    }
                }
                if let Some(i) = remove_tag {
                    let removed_name = self.settings.custom_tags[i].name.clone();
                    self.update_settings(ctx, |s| {
                        s.custom_tags.remove(i);
                    });
                    if self
                        .category_filter
                        .as_deref()
                        .is_some_and(|c| c.eq_ignore_ascii_case(&removed_name))
                    {
                        self.category_filter = None;
                    }
                }
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.add_sized(
                    [150.0, 24.0],
                    egui::TextEdit::singleline(&mut self.new_tag_name)
                        .hint_text("New tag name")
                        .font(FontId::new(12.0, FontFamily::Proportional)),
                );
                for ci in 0..6u8 {
                    let c = M3Palette::tag_swatch(ci);
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
                    if self.new_tag_color == ci {
                        ui.painter().circle_stroke(
                            r.center(),
                            8.5,
                            Stroke::new(1.6_f32, p.on_surface),
                        );
                    }
                    ui.painter().circle_filled(r.center(), 6.2, c);
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        self.new_tag_color = ci;
                    }
                }
                if assist_chip(ui, "Add tag", p).clicked() {
                    let name = self.new_tag_name.trim().to_string();
                    if !name.is_empty()
                        && !self
                            .settings
                            .custom_tags
                            .iter()
                            .any(|t| t.name.eq_ignore_ascii_case(&name))
                    {
                        let ci = self.new_tag_color;
                        self.update_settings(ctx, |s| {
                            s.custom_tags.push(CustomTag {
                                name,
                                color_index: ci,
                            });
                        });
                        self.new_tag_name.clear();
                        self.new_tag_color = (self.new_tag_color + 1) % 6;
                    }
                }
            });
        });

        // 4. Sync (PC ↔ Phone)
        card_frame(ui, "Sync (PC ↔ Phone)", &mut |ui| {
            if let Some(ref ts) = self.settings.sync.last_sync_at {
                ui.label(
                    RichText::new(format!("Last synced: {ts}"))
                        .size(11.0)
                        .color(p.muted),
                );
                ui.add_space(4.0);
            }

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
                for m in SyncMethod::ALL {
                    let selected = self.settings.sync.method.effective() == m;
                    if tiny_chip(
                        ui,
                        m.label(),
                        if selected {
                            p.primary
                        } else {
                            p.surface_container_low
                        },
                        if selected {
                            p.on_primary
                        } else {
                            p.on_surface_variant
                        },
                        if selected {
                            Stroke::NONE
                        } else {
                            Stroke::new(1.0_f32, p.outline_variant)
                        },
                    )
                    .clicked()
                    {
                        self.update_settings(ctx, |s| s.sync.method = m);
                        if m == SyncMethod::LocalWifi {
                            self.cached_local_ip = detect_local_ip();
                        }
                    }
                }
            });

            ui.add_space(8.0);
            match self.settings.sync.method.effective() {
                SyncMethod::None | SyncMethod::Other => {
                    ui.label(
                        RichText::new(
                            "Manual mode — use Export / Import backup below, or pick a sync method above.",
                        )
                        .size(11.5)
                        .color(p.muted),
                    );
                }
                SyncMethod::LocalWifi => {
                    let pairing_code = format!(
                        "tasks-sync://{}:{}?pin={}",
                        self.cached_local_ip,
                        self.settings.sync.wifi_port,
                        self.settings.sync.wifi_pin
                    );
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            let mut srv_on = self.wifi_server.is_some();
                            if ui
                                .checkbox(&mut srv_on, "Run Local Wi-Fi sync server")
                                .changed()
                            {
                                self.set_wifi_server_enabled(ctx, srv_on);
                            }
                            let url_str = format!(
                                "http://{}:{}",
                                self.cached_local_ip, self.settings.sync.wifi_port
                            );
                            ui.label(
                                RichText::new(format!("Address: {url_str}"))
                                    .size(11.5)
                                    .color(p.on_surface),
                            );
                            ui.label(
                                RichText::new(format!("PIN: {}", self.settings.sync.wifi_pin))
                                    .size(11.5)
                                    .color(p.on_surface),
                            );
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                if tiny_chip(
                                    ui,
                                    "Copy code",
                                    p.primary_container,
                                    p.on_primary_container,
                                    Stroke::NONE,
                                )
                                .on_hover_text("Copy tasks-sync:// pairing code for Android")
                                .clicked()
                                {
                                    ctx.copy_text(pairing_code.clone());
                                    self.show_toast("Copied pairing code", None);
                                }
                                if tiny_chip(
                                    ui,
                                    "Copy URL",
                                    p.surface_container_lowest,
                                    p.primary,
                                    Stroke::new(1.0_f32, p.outline_variant),
                                )
                                .clicked()
                                {
                                    ctx.copy_text(url_str);
                                    self.show_toast("Copied Wi-Fi address", None);
                                }
                                if tiny_chip(
                                    ui,
                                    "New PIN",
                                    p.surface_container,
                                    p.on_surface_variant,
                                    Stroke::NONE,
                                )
                                .clicked()
                                {
                                    let new_pin = generate_wifi_pin();
                                    self.update_settings(ctx, |s| s.sync.wifi_pin = new_pin);
                                }
                            });
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            paint_qr_code(ui, &pairing_code, 98.0);
                        });
                    });
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "Same Wi-Fi required. Syncs tasks, tags, streak, notes, links & images.",
                        )
                        .size(11.0)
                        .color(p.muted),
                    );
                }
                SyncMethod::SharedFolder => {
                    ui.label(
                        RichText::new("Syncthing / Google Drive / OneDrive folder:")
                            .size(11.5)
                            .color(p.on_surface_variant),
                    );
                    let mut folder = self.settings.sync.shared_folder.clone();
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut folder)
                                .hint_text(r"C:\Users\you\Syncthing\Tasks")
                                .desired_width(ui.available_width() - 6.0)
                                .font(FontId::new(12.0, FontFamily::Proportional)),
                        )
                        .changed()
                    {
                        self.update_settings(ctx, |s| s.sync.shared_folder = folder);
                    }
                    ui.add_space(5.0);
                    let lbl = if self.sync_in_flight {
                        "Syncing..."
                    } else {
                        "Sync folder now"
                    };
                    if assist_chip(ui, lbl, p).clicked() {
                        self.trigger_sync(ctx);
                    }
                }
                SyncMethod::GitHubGist => {
                    ui.label(
                        RichText::new("GitHub Token (gist scope):")
                            .size(11.5)
                            .color(p.on_surface_variant),
                    );
                    let mut tok = self.settings.sync.github_token.clone();
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut tok)
                                .password(true)
                                .hint_text("ghp_...")
                                .desired_width(ui.available_width() - 6.0)
                                .font(FontId::new(12.0, FontFamily::Proportional)),
                        )
                        .changed()
                    {
                        self.update_settings(ctx, |s| s.sync.github_token = tok);
                    }
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Gist ID (leave blank to auto-create private Gist):")
                            .size(11.5)
                            .color(p.on_surface_variant),
                    );
                    let mut gid = self.settings.sync.github_gist_id.clone();
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut gid)
                                .hint_text("Auto-created on first sync")
                                .desired_width(ui.available_width() - 6.0)
                                .font(FontId::new(12.0, FontFamily::Proportional)),
                        )
                        .changed()
                    {
                        self.update_settings(ctx, |s| s.sync.github_gist_id = gid);
                    }
                    ui.add_space(5.0);
                    ui.horizontal_wrapped(|ui| {
                        let lbl = if self.sync_in_flight {
                            "Syncing..."
                        } else {
                            "Sync GitHub now"
                        };
                        if assist_chip(ui, lbl, p).clicked() {
                            self.trigger_sync(ctx);
                        }
                        if !self.settings.sync.github_gist_id.trim().is_empty()
                            && tiny_chip(
                                ui,
                                "Copy Gist ID",
                                p.surface_container_lowest,
                                p.primary,
                                Stroke::new(1.0_f32, p.outline_variant),
                            )
                            .clicked()
                        {
                            ctx.copy_text(self.settings.sync.github_gist_id.trim().to_string());
                            self.show_toast("Copied Gist ID", None);
                        }
                    });
                }
            }

            if matches!(
                self.settings.sync.method.effective(),
                SyncMethod::SharedFolder | SyncMethod::GitHubGist
            ) {
                ui.add_space(4.0);
                let mut auto_s = self.settings.sync.auto_sync;
                if ui
                    .checkbox(&mut auto_s, "Auto-sync on startup and after edits")
                    .changed()
                {
                    self.update_settings(ctx, |s| s.sync.auto_sync = auto_s);
                }
            }

            if !self.sync_status.is_empty() {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(&self.sync_status)
                        .size(11.5)
                        .color(if self.sync_status.to_lowercase().contains("error") {
                            p.error
                        } else {
                            p.on_surface_variant
                        }),
                );
            }
        });

        // 5. Backup & Storage
        card_frame(ui, "Backup & Storage", &mut |ui| {
            ui.horizontal_wrapped(|ui| {
                if assist_chip(ui, "Export backup", p).clicked() {
                    match export_backup(&self.tasks) {
                        Ok(path) => {
                            let name = path
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("backup.json");
                            let folder = path
                                .parent()
                                .and_then(|d| d.file_name())
                                .and_then(|n| n.to_str())
                                .unwrap_or("folder");
                            self.show_toast(format!("Exported to {folder}: {name}"), None);
                        }
                        Err(err) => {
                            self.show_toast(format!("Export failed: {err}"), None);
                        }
                    }
                }
                if assist_chip(ui, "Import backup", p).clicked() {
                    match find_latest_backup() {
                        Some(path) => match import_backup_file(&path) {
                            Ok(loaded) => self.pending_import = Some((path, loaded)),
                            Err(err) => self.show_toast(err, None),
                        },
                        None => self.show_toast("No tasks-backup-*.json found", None),
                    }
                }
                if tiny_chip(
                    ui,
                    "Clean unused images",
                    p.surface_container_low,
                    p.on_surface_variant,
                    Stroke::new(1.0_f32, p.outline_variant),
                )
                .clicked()
                {
                    let removed = cleanup_orphaned_attachments(&self.tasks);
                    if removed > 0 {
                        self.show_toast(
                            format!(
                                "Removed {removed} unused image{}",
                                if removed == 1 { "" } else { "s" }
                            ),
                            None,
                        );
                    } else {
                        self.show_toast("All attachments are in use", None);
                    }
                }
            });

            if let Some((ref path, ref imported)) = self.pending_import.clone() {
                let fname = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("backup.json");
                ui.add_space(7.0);
                Frame::NONE
                    .fill(p.primary_container)
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(semibold_text(
                                &format!("Found {fname} ({} tasks):", imported.len()),
                                11.5,
                                p.on_primary_container,
                            ));
                            if tiny_chip(ui, "Merge", p.primary, p.on_primary, Stroke::NONE)
                                .clicked()
                            {
                                let existing_ids: HashSet<u128> =
                                    self.tasks.iter().map(|t| t.id).collect();
                                let mut added = 0;
                                for t in imported {
                                    if !existing_ids.contains(&t.id) {
                                        self.tasks.push(t.clone());
                                        added += 1;
                                    }
                                }
                                self.persist_tasks();
                                self.pending_import = None;
                                self.show_toast(format!("Merged {added} new tasks"), None);
                            }
                            if tiny_chip(
                                ui,
                                "Replace",
                                p.error_container,
                                p.on_error_container,
                                Stroke::NONE,
                            )
                            .clicked()
                            {
                                let count = imported.len();
                                self.tasks = imported.clone();
                                self.persist_tasks();
                                self.pending_import = None;
                                self.show_toast(format!("Restored {count} tasks"), None);
                            }
                            if tiny_chip(
                                ui,
                                "Cancel",
                                Color32::TRANSPARENT,
                                p.on_primary_container,
                                Stroke::NONE,
                            )
                            .clicked()
                            {
                                self.pending_import = None;
                            }
                        });
                    });
            }
        });
    }

    fn render_composer_card(&mut self, ui: &mut egui::Ui, now: NaiveDateTime, p: &M3Palette) {
        Frame::NONE
            .fill(p.surface_container_lowest)
            .corner_radius(CornerRadius::same(18))
            .stroke(Stroke::new(1.0_f32, p.outline_variant))
            .shadow(p.card_shadow(false))
            .inner_margin(Margin::symmetric(14, 11))
            .show(ui, |ui| {
                let inner_w = ui.available_width();
                let btn_w = 78.0_f32;
                let input_w = (inner_w - btn_w - 10.0).max(120.0);

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let mut enter_pressed = false;
                    let mut task_edit_id = None;

                    Frame::NONE
                        .fill(p.surface_container_low)
                        .corner_radius(CornerRadius::same(13))
                        .inner_margin(Margin::symmetric(12, 7))
                        .show(ui, |ui| {
                            ui.set_width((input_w - 24.0).max(80.0));
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut self.new_task_text)
                                    .hint_text(
                                        RichText::new(
                                            "Add task... (try \"call mom tomorrow 6pm\" or \"in 20m\")",
                                        )
                                        .color(p.muted),
                                    )
                                    .font(FontId::new(
                                        13.8 * self.settings.font_scale,
                                        FontFamily::Proportional,
                                    ))
                                    .desired_width(ui.available_width())
                                    .frame(false),
                            );
                            task_edit_id = Some(resp.id);
                            if self.composer_focus_requested {
                                self.composer_focus_requested = false;
                                resp.request_focus();
                            }
                            if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                                enter_pressed = true;
                            }
                        });

                    if primary_pill_button(ui, "+  Add", btn_w, 34.0, p).clicked() || enter_pressed
                    {
                        self.add_task(now);
                        if !self.show_composer {
                            return;
                        }
                        if let Some(id) = task_edit_id {
                            ui.memory_mut(|m| m.request_focus(id));
                        }
                    }
                });

                // Live natural-language due preview badge
                if self.new_due_text.trim().is_empty() && !self.new_task_text.trim().is_empty() {
                    let (_, detected) = extract_natural_due(&self.new_task_text, now);
                    if let Some(due_str) = detected {
                        ui.add_space(4.0);
                        pill_badge(
                            ui,
                            &format!("Auto-due: {}", format_friendly_due(&due_str, now)),
                            p.primary_container,
                            p.on_primary_container,
                        );
                    }
                }

                if self.show_composer_notes {
                    ui.add_space(6.0);
                    Frame::NONE
                        .fill(p.surface_container_low)
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.set_width((ui.available_width() - 20.0).max(80.0));
                            ui.add(
                                egui::TextEdit::singleline(&mut self.new_notes)
                                    .hint_text(RichText::new("Optional note...").color(p.muted))
                                    .font(FontId::new(12.5, FontFamily::Proportional))
                                    .desired_width(ui.available_width())
                                    .frame(false),
                            );
                        });
                }

                ui.add_space(7.0);
                let (div_rect, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                ui.painter()
                    .rect_filled(div_rect, CornerRadius::ZERO, p.divider);
                ui.add_space(6.0);

                ui.horizontal(|ui| {
                    let (clock_rect, _) =
                        ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                    paint_clock_icon(ui.painter(), clock_rect, p.on_surface_variant);

                    let due_resp = ui.add_sized(
                        [142.0, 24.0],
                        egui::TextEdit::singleline(&mut self.new_due_text)
                            .hint_text(RichText::new("YYYY-MM-DD HH:MM").color(p.muted))
                            .font(FontId::monospace(11.5))
                            .margin(Margin::symmetric(2, 3))
                            .frame(false),
                    );
                    if due_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        self.add_task(now);
                    }

                    if icon_button(
                        ui,
                        Icon::Calendar,
                        24.0,
                        if self.picker.open {
                            p.primary
                        } else {
                            p.on_surface_variant
                        },
                        p.primary_container,
                        p.surface_container_lowest,
                        "Pick date & time",
                    )
                    .clicked()
                    {
                        self.picker.open = !self.picker.open;
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if !self.new_due_text.is_empty()
                            && tiny_chip(
                                ui,
                                "×",
                                p.error_container,
                                p.on_error_container,
                                Stroke::NONE,
                            )
                            .on_hover_text("Clear due date")
                            .clicked()
                        {
                            self.new_due_text.clear();
                            self.input_error = None;
                        }
                        if assist_chip(ui, "Tmrw 9a", p).clicked() {
                            self.new_due_text = preset_tomorrow_9();
                            self.input_error = None;
                        }
                        if assist_chip(ui, "6 PM", p).clicked() {
                            self.new_due_text = preset_today_18();
                            self.input_error = None;
                        }
                        if assist_chip(ui, "+1h", p).clicked() {
                            self.new_due_text = (now + ChronoDuration::hours(1))
                                .format(DUE_FORMAT)
                                .to_string();
                            self.input_error = None;
                        }
                        if assist_chip(ui, "+1m", p).clicked() {
                            self.new_due_text = (now + ChronoDuration::minutes(1))
                                .format(DUE_FORMAT)
                                .to_string();
                            self.input_error = None;
                        }
                    });
                });

                if self.picker.open {
                    ui.add_space(7.0);
                    if let Some(chosen) = render_date_picker(ui, &mut self.picker, p) {
                        self.new_due_text = chosen;
                        self.input_error = None;
                        self.picker.open = false;
                    }
                }

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;

                    egui::ComboBox::from_id_salt("new_priority")
                        .width(82.0)
                        .selected_text(semibold_text(
                            self.new_priority.label(),
                            11.5,
                            p.priority_color(self.new_priority),
                        ))
                        .show_ui(ui, |ui| {
                            for pr in [Priority::High, Priority::Medium, Priority::Low] {
                                ui.selectable_value(&mut self.new_priority, pr, pr.full_label());
                            }
                        });

                    let tag_label = if self.new_category.is_empty() {
                        "No tag"
                    } else {
                        &self.new_category
                    };
                    egui::ComboBox::from_id_salt("new_category")
                        .width(92.0)
                        .selected_text(semibold_text(tag_label, 11.5, p.on_surface_variant))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.new_category, String::new(), "No tag");
                            for tag in &self.settings.custom_tags {
                                ui.selectable_value(
                                    &mut self.new_category,
                                    tag.name.clone(),
                                    &tag.name,
                                );
                            }
                        });

                    egui::ComboBox::from_id_salt("new_recurrence")
                        .width(94.0)
                        .selected_text(semibold_text(
                            self.new_recurrence.label(),
                            11.5,
                            p.on_surface_variant,
                        ))
                        .show_ui(ui, |ui| {
                            for rec in [
                                Recurrence::None,
                                Recurrence::Daily,
                                Recurrence::Weekdays,
                                Recurrence::Weekly,
                            ] {
                                ui.selectable_value(&mut self.new_recurrence, rec, rec.label());
                            }
                        });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let lbl = if self.show_composer_notes {
                            "Hide note"
                        } else {
                            "+ Note"
                        };
                        if tiny_chip(
                            ui,
                            lbl,
                            if self.show_composer_notes {
                                p.primary_container
                            } else {
                                Color32::TRANSPARENT
                            },
                            if self.show_composer_notes {
                                p.on_primary_container
                            } else {
                                p.muted
                            },
                            Stroke::NONE,
                        )
                        .clicked()
                        {
                            self.show_composer_notes = !self.show_composer_notes;
                        }
                    });
                });
            });
    }
}

// ============================================================================
// Task List View (with Drag-Reorder + Subtasks + Animated Cats)
// ============================================================================

impl TodoApp {
    fn sorted_indices(&self, indices: &mut [usize]) {
        match self.sort_order {
            SortOrder::Manual => {}
            SortOrder::DueSoon => {
                indices.sort_by(|&a, &b| {
                    let ta = &self.tasks[a];
                    let tb = &self.tasks[b];
                    ta.completed.cmp(&tb.completed).then_with(|| {
                        match (&ta.due_at, &tb.due_at) {
                            (Some(da), Some(db)) => da.cmp(db),
                            (Some(_), None) => std::cmp::Ordering::Less,
                            (None, Some(_)) => std::cmp::Ordering::Greater,
                            (None, None) => tb.id.cmp(&ta.id),
                        }
                    })
                });
            }
            SortOrder::PriorityHigh => {
                indices.sort_by(|&a, &b| {
                    let ta = &self.tasks[a];
                    let tb = &self.tasks[b];
                    ta.completed
                        .cmp(&tb.completed)
                        .then_with(|| tb.priority.cmp(&ta.priority))
                        .then_with(|| tb.id.cmp(&ta.id))
                });
            }
            SortOrder::Newest => {
                indices.sort_by(|&a, &b| self.tasks[b].id.cmp(&self.tasks[a].id));
            }
        }
    }

    fn matches_filters(&self, task: &Task, query: &str) -> bool {
        let filter_ok = match self.filter {
            Filter::All => true,
            Filter::Active => !task.completed,
            Filter::Completed => task.completed,
        };
        if !filter_ok {
            return false;
        }
        let cat_ok = match &self.category_filter {
            Some(cat) => task.has_tag() && task.category.eq_ignore_ascii_case(cat),
            None => true,
        };
        if !cat_ok {
            return false;
        }
        query.is_empty()
            || task.text.to_lowercase().contains(query)
            || task.notes.to_lowercase().contains(query)
            || task.category.to_lowercase().contains(query)
            || task
                .subtasks
                .iter()
                .any(|s| s.text.to_lowercase().contains(query))
    }

    fn render_task_list(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        now: NaiveDateTime,
        total: usize,
        query: &str,
        p: &M3Palette,
        time: f64,
    ) {
        let mut visible_indices: Vec<usize> = self
            .tasks
            .iter()
            .enumerate()
            .filter(|(_, t)| self.matches_filters(t, query))
            .map(|(i, _)| i)
            .collect();
        self.sorted_indices(&mut visible_indices);

        let allow_drag = self.sort_order == SortOrder::Manual;
        let is_dragging = self.dragging_task_id.is_some();
        let pointer_pos = ctx.pointer_interact_pos();
        let pointer_released = ctx.input(|i| i.pointer.any_released());
        if is_dragging {
            ctx.set_cursor_icon(CursorIcon::Grabbing);
        }

        let compact = self.settings.compact_mode;
        let pad_v = if compact { 7 } else { 11 };
        let gap_v = if compact { 5.0 } else { 8.0 };
        let font_sz = 13.8 * self.settings.font_scale;

        let mut toggle_req: Option<(u128, bool)> = None;
        let mut snooze_req: Option<(u128, i64)> = None;
        let mut edit_req: Option<u128> = None;
        let mut delete_req: Option<u128> = None;
        let mut open_current_req: Option<u128> = None;
        let mut commit_edit_req = false;
        let mut cancel_edit_req = false;
        let mut drop_before: Option<u128> = None;
        let mut subtask_toggle: Option<(u128, u128, bool)> = None;
        let mut subtask_delete: Option<(u128, u128)> = None;
        let mut subtask_add: Option<(u128, String)> = None;

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let clip = ui.clip_rect();

                if visible_indices.is_empty() {
                    ui.add_space(16.0);
                    Frame::NONE
                        .fill(p.surface_container_lowest)
                        .corner_radius(CornerRadius::same(20))
                        .stroke(Stroke::new(1.0_f32, p.outline_variant))
                        .inner_margin(Margin::symmetric(24, 34))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.vertical_centered(|ui| {
                                let (cat_rect, _) =
                                    ui.allocate_exact_size(Vec2::splat(68.0), Sense::hover());
                                let empty_mood = if self.filter == Filter::Completed
                                    || (self.filter == Filter::Active
                                        && total > 0
                                        && query.is_empty())
                                {
                                    CatMood::Happy
                                } else {
                                    CatMood::Sleep
                                };
                                ui.painter().circle_filled(
                                    cat_rect.center(),
                                    34.0,
                                    if empty_mood == CatMood::Happy {
                                        p.success_container
                                    } else {
                                        p.primary_container
                                    },
                                );
                                paint_cat_face(
                                    ui.painter(),
                                    cat_rect.shrink(9.0),
                                    empty_mood,
                                    Color32::WHITE,
                                    Color32::from_rgb(244, 143, 177),
                                    Color32::from_rgb(22, 38, 68),
                                    if empty_mood == CatMood::Happy {
                                        p.success
                                    } else {
                                        p.primary
                                    },
                                    time,
                                );
                                ui.add_space(12.0);
                                let (title, desc) = if !query.is_empty() {
                                    ("No matching tasks", "The cat couldn't find that keyword.")
                                } else {
                                    match self.filter {
                                        Filter::All => (
                                            "No tasks yet",
                                            "Type something above to add your first task.",
                                        ),
                                        Filter::Active => (
                                            "All tasks done!",
                                            "Purrfect — all cats are happy.",
                                        ),
                                        Filter::Completed => (
                                            "No happy cats yet",
                                            "Click a cat icon on a task to complete it.",
                                        ),
                                    }
                                };
                                ui.label(semibold_text(title, 15.0, p.on_surface));
                                ui.add_space(3.0);
                                ui.label(RichText::new(desc).size(12.5).color(p.muted));
                            });
                        });
                    return;
                }

                let mut indicator_y: Option<f32> = None;
                let mut chosen_before = false;

                for idx in visible_indices {
                    let task = &self.tasks[idx];
                    let id = task.id;
                    let is_overdue = is_task_overdue(task, now);
                    let is_editing = self.editing_id == Some(id);
                    let is_being_dragged = self.dragging_task_id == Some(id);
                    let is_expanded = self.expanded_subtasks.contains(&id);

                    let card_id = ui.make_persistent_id(("task_card", id));
                    let prev_rect: Option<Rect> = ui.data(|d| d.get_temp(card_id));
                    let card_hovered =
                        prev_rect.is_some_and(|r| ui.rect_contains_pointer(r)) && !is_editing;

                    let card_fill = if is_being_dragged {
                        p.surface_container
                    } else if task.completed && !is_editing {
                        p.surface_container_low
                    } else {
                        p.surface_container_lowest
                    };

                    let card_border = if is_editing || is_being_dragged {
                        Stroke::new(1.6_f32, p.primary)
                    } else if is_overdue {
                        Stroke::new(1.2_f32, p.error)
                    } else if card_hovered {
                        Stroke::new(1.1_f32, p.outline)
                    } else {
                        Stroke::new(1.0_f32, p.outline_variant)
                    };

                    let frame_resp = Frame::NONE
                        .fill(card_fill)
                        .corner_radius(CornerRadius::same(16))
                        .stroke(card_border)
                        .shadow(if task.completed && !card_hovered {
                            Shadow::NONE
                        } else {
                            p.card_shadow(card_hovered)
                        })
                        .inner_margin(Margin::symmetric(12, pad_v))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());

                            if is_editing {
                                let mut checked_val = task.completed;
                                let (save, cancel, toggled, deleted) = render_edit_card_body(
                                    ui,
                                    id,
                                    &mut checked_val,
                                    is_overdue || task.priority == Priority::High,
                                    &mut self.editing_text,
                                    &mut self.editing_notes,
                                    &mut self.editing_due,
                                    &mut self.editing_priority,
                                    &mut self.editing_category,
                                    &mut self.editing_recurrence,
                                    &self.settings.custom_tags,
                                    self.editing_error.as_deref(),
                                    p,
                                    card_fill,
                                    time,
                                );
                                if deleted {
                                    delete_req = Some(id);
                                } else {
                                    if toggled {
                                        toggle_req = Some((id, checked_val));
                                    }
                                    if save {
                                        commit_edit_req = true;
                                    }
                                    if cancel {
                                        cancel_edit_req = true;
                                    }
                                }
                            } else {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 7.0;

                                    // Drag grip (only in Manual sort)
                                    if allow_drag {
                                        let (grip_r, grip_resp) = ui.allocate_exact_size(
                                            Vec2::new(11.0, 24.0),
                                            Sense::drag(),
                                        );
                                        paint_grip_dots(
                                            ui.painter(),
                                            grip_r,
                                            if grip_resp.hovered() || is_being_dragged {
                                                p.primary
                                            } else if card_hovered {
                                                p.outline
                                            } else {
                                                p.outline_variant
                                            },
                                        );
                                        if grip_resp.drag_started() {
                                            self.dragging_task_id = Some(id);
                                        }
                                        let _ = grip_resp
                                            .on_hover_cursor(if is_dragging {
                                                CursorIcon::Grabbing
                                            } else {
                                                CursorIcon::Grab
                                            })
                                            .on_hover_text("Drag to reorder");
                                    }

                                    let mut checked_val = task.completed;
                                    let mood = if task.completed {
                                        CatMood::Happy
                                    } else if is_overdue || task.priority == Priority::High {
                                        CatMood::Hurry
                                    } else {
                                        CatMood::Sleep
                                    };
                                    let cat_sz = if compact { 28.0 } else { 34.0 };
                                    if cat_status_button(
                                        ui,
                                        &mut checked_val,
                                        mood,
                                        p,
                                        cat_sz,
                                        time,
                                    )
                                    .changed()
                                    {
                                        toggle_req = Some((id, checked_val));
                                    }

                                    let actions_w = 88.0_f32;
                                    let center_w =
                                        (ui.available_width() - actions_w - 8.0).max(80.0);
                                    let mut opened_here = false;

                                    let note_preview = task
                                        .notes
                                        .lines()
                                        .map(str::trim)
                                        .find(|l| !l.is_empty());
                                    let (sub_done, sub_total) = task.subtask_counts();
                                    let img_count = task.images.len();
                                    let link_count = task.links.len();
                                    let show_badges = task.due_at.is_some()
                                        || task.priority == Priority::High
                                        || task.has_tag()
                                        || task.recurrence != Recurrence::None
                                        || sub_total > 0
                                        || img_count > 0
                                        || link_count > 0;

                                    let text_line_h = ui.fonts(|f| {
                                        f.layout(
                                            task.text.clone(),
                                            FontId::new(font_sz, FontFamily::Proportional),
                                            p.on_surface,
                                            center_w,
                                        )
                                        .rect
                                        .height()
                                    });
                                    let top_pad = if note_preview.is_none() && !show_badges {
                                        ((cat_sz - text_line_h) * 0.5).max(0.0)
                                    } else {
                                        1.5
                                    };

                                    let center_resp = ui.allocate_ui_with_layout(
                                        Vec2::new(center_w, cat_sz),
                                        Layout::top_down(Align::LEFT),
                                        |ui| {
                                            ui.set_width(center_w);
                                            ui.spacing_mut().item_spacing.y = 3.0;
                                            if top_pad > 0.0 {
                                                ui.add_space(top_pad);
                                            }

                                            let text_rich = if task.completed {
                                                RichText::new(&task.text)
                                                    .size(font_sz)
                                                    .strikethrough()
                                                    .color(p.muted)
                                            } else {
                                                RichText::new(&task.text)
                                                    .size(font_sz)
                                                    .color(p.on_surface)
                                            };
                                            let title_resp = ui
                                                .add(
                                                    egui::Label::new(text_rich)
                                                        .wrap()
                                                        .sense(Sense::click()),
                                                )
                                                .on_hover_text(
                                                    "Double-click to open in Ongoing",
                                                );
                                            if title_resp.double_clicked() {
                                                opened_here = true;
                                            }

                                            if let Some(preview) = note_preview {
                                                let notes_resp = ui
                                                    .add(
                                                        egui::Label::new(
                                                            RichText::new(preview)
                                                                .size(
                                                                    11.8 * self.settings.font_scale,
                                                                )
                                                                .color(p.on_surface_variant),
                                                        )
                                                        .truncate()
                                                        .sense(Sense::click()),
                                                    )
                                                    .on_hover_text(
                                                        "Double-click to open in Ongoing",
                                                    );
                                                if notes_resp.double_clicked() {
                                                    opened_here = true;
                                                }
                                            }

                                            if show_badges {
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.spacing_mut().item_spacing =
                                                        Vec2::new(5.0, 3.0);

                                                    if let Some(ref due_str) = task.due_at {
                                                        let friendly =
                                                            format_friendly_due(due_str, now);
                                                        let (bg, fg, lbl) = if task.completed {
                                                            (
                                                                p.surface_container,
                                                                p.muted,
                                                                friendly,
                                                            )
                                                        } else if is_overdue {
                                                            (
                                                                p.error_container,
                                                                p.on_error_container,
                                                                format!("Overdue · {friendly}"),
                                                            )
                                                        } else {
                                                            (
                                                                p.primary_container,
                                                                p.on_primary_container,
                                                                friendly,
                                                            )
                                                        };
                                                        pill_badge(ui, &lbl, bg, fg);
                                                    }

                                                    if !task.completed
                                                        && task.priority == Priority::High
                                                    {
                                                        pill_badge(
                                                            ui,
                                                            "High",
                                                            p.error_container,
                                                            p.on_error_container,
                                                        );
                                                    }

                                                    if task.has_tag() {
                                                        let (c_bg, c_fg) = p.tag_colors_for_name(
                                                            &task.category,
                                                            &self.settings.custom_tags,
                                                        );
                                                        pill_badge(ui, &task.category, c_bg, c_fg);
                                                    }

                                                    if task.recurrence != Recurrence::None {
                                                        pill_badge(
                                                            ui,
                                                            task.recurrence.short_label(),
                                                            p.surface_container,
                                                            p.on_surface_variant,
                                                        );
                                                    }

                                                    if sub_total > 0 {
                                                        let (sbg, sfg) = if sub_done == sub_total {
                                                            (p.success_container, p.success)
                                                        } else {
                                                            (
                                                                p.surface_container,
                                                                p.on_surface_variant,
                                                            )
                                                        };
                                                        pill_badge(
                                                            ui,
                                                            &format!("{sub_done}/{sub_total}"),
                                                            sbg,
                                                            sfg,
                                                        );
                                                    }

                                                    if img_count > 0 {
                                                        pill_badge(
                                                            ui,
                                                            &format!(
                                                                "{img_count} img"
                                                            ),
                                                            p.surface_container,
                                                            p.on_surface_variant,
                                                        );
                                                    }

                                                    if link_count > 0 {
                                                        pill_badge(
                                                            ui,
                                                            &format!(
                                                                "{link_count} link{}",
                                                                if link_count == 1 { "" } else { "s" }
                                                            ),
                                                            p.primary_container,
                                                            p.on_primary_container,
                                                        );
                                                    }

                                                    if is_overdue {
                                                        if tiny_chip(
                                                            ui,
                                                            "+15m",
                                                            p.surface_container_low,
                                                            p.on_surface,
                                                            Stroke::new(1.0_f32, p.outline_variant),
                                                        )
                                                        .on_hover_text("Snooze 15 minutes")
                                                        .clicked()
                                                        {
                                                            snooze_req = Some((id, 15));
                                                        }
                                                        if tiny_chip(
                                                            ui,
                                                            "+1h",
                                                            p.surface_container_low,
                                                            p.on_surface,
                                                            Stroke::new(1.0_f32, p.outline_variant),
                                                        )
                                                        .on_hover_text("Snooze 1 hour")
                                                        .clicked()
                                                        {
                                                            snooze_req = Some((id, 60));
                                                        }
                                                    }
                                                });
                                            }
                                        },
                                    );

                                    if opened_here
                                        || (!is_dragging
                                            && ui.rect_contains_pointer(center_resp.response.rect)
                                            && ui.input(|i| {
                                                i.pointer.button_double_clicked(
                                                    egui::PointerButton::Primary,
                                                )
                                            }))
                                    {
                                        open_current_req = Some(id);
                                    }

                                    // Right action icons: Subtasks / Edit / Delete
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 2.0;
                                        if icon_button(
                                            ui,
                                            Icon::Checklist,
                                            26.0,
                                            if is_expanded {
                                                p.primary
                                            } else if card_hovered {
                                                p.on_surface_variant
                                            } else {
                                                p.muted
                                            },
                                            p.surface_container,
                                            card_fill,
                                            "Subtasks",
                                        )
                                        .clicked()
                                        {
                                            if is_expanded {
                                                self.expanded_subtasks.remove(&id);
                                            } else {
                                                self.expanded_subtasks.insert(id);
                                                self.subtask_draft_task = Some(id);
                                                self.subtask_draft.clear();
                                            }
                                        }
                                        if icon_button(
                                            ui,
                                            Icon::Edit,
                                            26.0,
                                            if card_hovered {
                                                p.on_surface_variant
                                            } else {
                                                p.muted
                                            },
                                            p.surface_container,
                                            card_fill,
                                            "Edit task",
                                        )
                                        .clicked()
                                        {
                                            edit_req = Some(id);
                                        }
                                        if icon_button(
                                            ui,
                                            Icon::Trash,
                                            26.0,
                                            if card_hovered { p.error } else { p.muted },
                                            p.error_container,
                                            card_fill,
                                            "Delete task",
                                        )
                                        .clicked()
                                        {
                                            delete_req = Some(id);
                                        }
                                    });
                                });

                                // Expandable Subtasks Checklist
                                if is_expanded {
                                    ui.add_space(6.0);
                                    ui.horizontal(|ui| {
                                        ui.add_space(if allow_drag { 44.0 } else { 36.0 });
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = 4.0;
                                            for sub in &task.subtasks {
                                                ui.horizontal(|ui| {
                                                    let mut sc = sub.completed;
                                                    if ui.checkbox(&mut sc, "").changed() {
                                                        subtask_toggle = Some((id, sub.id, sc));
                                                    }
                                                    let txt = if sub.completed {
                                                        RichText::new(&sub.text)
                                                            .size(12.2)
                                                            .strikethrough()
                                                            .color(p.muted)
                                                    } else {
                                                        RichText::new(&sub.text)
                                                            .size(12.2)
                                                            .color(p.on_surface)
                                                    };
                                                    ui.label(txt);
                                                    if icon_button(
                                                        ui,
                                                        Icon::Close,
                                                        18.0,
                                                        p.muted,
                                                        p.error_container,
                                                        card_fill,
                                                        "Delete subtask",
                                                    )
                                                    .clicked()
                                                    {
                                                        subtask_delete = Some((id, sub.id));
                                                    }
                                                });
                                            }
                                            ui.horizontal(|ui| {
                                                if self.subtask_draft_task != Some(id) {
                                                    let mut tmp = String::new();
                                                    let r = ui.add_sized(
                                                        [180.0, 22.0],
                                                        egui::TextEdit::singleline(&mut tmp)
                                                            .hint_text("Add subtask...")
                                                            .font(FontId::new(
                                                                12.0,
                                                                FontFamily::Proportional,
                                                            )),
                                                    );
                                                    if r.gained_focus() || !tmp.is_empty() {
                                                        self.subtask_draft_task = Some(id);
                                                        self.subtask_draft = tmp;
                                                    }
                                                } else {
                                                    let r = ui.add_sized(
                                                        [180.0, 22.0],
                                                        egui::TextEdit::singleline(
                                                            &mut self.subtask_draft,
                                                        )
                                                        .hint_text("Add subtask... (Enter)")
                                                        .font(FontId::new(
                                                            12.0,
                                                            FontFamily::Proportional,
                                                        )),
                                                    );
                                                    let enter = r.lost_focus()
                                                        && ui.input(|i| i.key_pressed(Key::Enter));
                                                    if (enter || assist_chip(ui, "+", p).clicked())
                                                        && !self.subtask_draft.trim().is_empty()
                                                    {
                                                        subtask_add = Some((
                                                            id,
                                                            self.subtask_draft.trim().to_string(),
                                                        ));
                                                    }
                                                }
                                            });
                                        });
                                    });
                                }
                            }
                        });

                    ui.data_mut(|d| d.insert_temp(card_id, frame_resp.response.rect));

                    // Insertion line calculation while dragging
                    if is_dragging && !chosen_before {
                        if let Some(pos) = pointer_pos {
                            if pos.y < frame_resp.response.rect.center().y {
                                drop_before = Some(id);
                                indicator_y = Some(frame_resp.response.rect.top() - gap_v * 0.5);
                                chosen_before = true;
                            }
                        }
                    }

                    // Clipped left accent stripe for urgent tasks
                    if !is_editing
                        && !task.completed
                        && (is_overdue || task.priority == Priority::High)
                    {
                        let r = frame_resp.response.rect;
                        let bar = Rect::from_min_max(
                            Pos2::new(r.left() + 1.0, r.top() + 11.0),
                            Pos2::new(r.left() + 4.5, r.bottom() - 11.0),
                        );
                        ui.painter()
                            .with_clip_rect(clip)
                            .rect_filled(bar, CornerRadius::same(2), p.error);
                    }

                    ui.add_space(gap_v);
                }

                if is_dragging {
                    if let Some(y) = indicator_y {
                        let line = Rect::from_min_max(
                            Pos2::new(ui.min_rect().left() + 6.0, y - 1.5),
                            Pos2::new(ui.max_rect().right() - 6.0, y + 1.5),
                        );
                        ui.painter()
                            .with_clip_rect(clip)
                            .rect_filled(line, CornerRadius::same(2), p.primary);
                    }
                }
            });

        // Floating drag preview
        if let Some(drag_id) = self.dragging_task_id {
            if let (Some(pos), Some(drag_task)) = (
                pointer_pos,
                self.tasks.iter().find(|t| t.id == drag_id),
            ) {
                egui::Area::new("list_drag_preview".into())
                    .interactable(false)
                    .fixed_pos(pos + Vec2::new(12.0, 10.0))
                    .order(egui::Order::Tooltip)
                    .show(ctx, |ui| {
                        Frame::NONE
                            .fill(p.surface_container_lowest)
                            .corner_radius(CornerRadius::same(12))
                            .stroke(Stroke::new(1.5_f32, p.primary))
                            .shadow(p.card_shadow(true))
                            .inner_margin(Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.set_max_width(240.0);
                                ui.label(semibold_text(&drag_task.text, 12.8, p.on_surface));
                            });
                    });
            }
            if pointer_released {
                self.reorder_task(drag_id, drop_before);
                self.dragging_task_id = None;
            }
        }

        // Apply deferred mutations cleanly
        if let Some((tid, sid, sc)) = subtask_toggle {
            if let Some(t) = self.tasks.iter_mut().find(|t| t.id == tid) {
                if let Some(s) = t.subtasks.iter_mut().find(|s| s.id == sid) {
                    s.completed = sc;
                    t.updated_at = now_epoch_ms();
                }
            }
            self.persist_tasks();
        }
        if let Some((tid, sid)) = subtask_delete {
            if let Some(t) = self.tasks.iter_mut().find(|t| t.id == tid) {
                t.subtasks.retain(|s| s.id != sid);
                t.updated_at = now_epoch_ms();
            }
            self.persist_tasks();
        }
        if let Some((tid, text)) = subtask_add {
            if let Some(t) = self.tasks.iter_mut().find(|t| t.id == tid) {
                t.subtasks.push(Subtask {
                    id: next_id(),
                    text,
                    completed: false,
                });
                t.updated_at = now_epoch_ms();
            }
            self.subtask_draft.clear();
            self.persist_tasks();
        }
        if let Some((id, checked)) = toggle_req {
            self.toggle_task(ctx, id, checked, now);
        }
        if let Some((id, mins)) = snooze_req {
            if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                t.due_at = Some(
                    (now + ChronoDuration::minutes(mins))
                        .format(DUE_FORMAT)
                        .to_string(),
                );
                t.notified = false;
                t.updated_at = now_epoch_ms();
                self.persist_tasks();
            }
        }
        if commit_edit_req {
            self.commit_active_edit();
        }
        if cancel_edit_req {
            self.cancel_edit();
        }
        if let Some(id) = edit_req {
            if let Some(t) = self.tasks.iter().find(|t| t.id == id).cloned() {
                self.begin_edit(&t);
            }
        }
        if let Some(id) = delete_req {
            self.delete_task(id);
        }
        if let Some(id) = open_current_req {
            self.open_in_current_tab(id);
        }
    }

    fn render_current_task_view(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        now: NaiveDateTime,
        p: &M3Palette,
        time: f64,
    ) {
        let Some(id) = self.current_task_id else {
            Frame::NONE
                .fill(p.surface_container_lowest)
                .corner_radius(CornerRadius::same(18))
                .stroke(Stroke::new(1.0_f32, p.outline_variant))
                .inner_margin(Margin::same(28))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.vertical_centered(|ui| {
                        let (cat_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(68.0), Sense::hover());
                        ui.painter().circle_filled(
                            cat_rect.center(),
                            34.0,
                            p.primary_container,
                        );
                        paint_cat_face(
                            ui.painter(),
                            cat_rect.shrink(9.0),
                            CatMood::Sleep,
                            Color32::WHITE,
                            Color32::from_rgb(244, 143, 177),
                            Color32::from_rgb(22, 38, 68),
                            p.primary,
                            time,
                        );
                        ui.add_space(12.0);
                        ui.label(semibold_text("No ongoing task selected", 15.5, p.on_surface));
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(
                                "Double-click any task in the Tasks tab to open its notepad here.",
                            )
                            .size(12.5)
                            .color(p.muted),
                        );
                        ui.add_space(12.0);
                        let back_btn = egui::Button::new(semibold_text(
                            "Go to Tasks",
                            12.5,
                            p.on_primary,
                        ))
                        .fill(p.primary)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(14))
                        .min_size(Vec2::new(110.0, 32.0));
                        if ui
                            .add(back_btn)
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .clicked()
                        {
                            self.active_tab = AppTab::Tasks;
                        }
                    });
                });
            return;
        };

        // Support drag-and-drop image files onto the Ongoing notepad page
        let dropped_paths: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        for path in dropped_paths {
            self.attach_image_from_path(id, &path);
        }

        // Ctrl+S forces immediate notepad save
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(Key::S)) {
            self.flush_notepad_save();
            self.show_toast("Notes saved", None);
        }

        // Ctrl+V attaches an image from clipboard directly into this Ongoing notepad
        let mut paste_image_req = false;
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(Key::V)) {
            paste_image_req = true;
        }

        let Some(task) = self.tasks.iter().find(|t| t.id == id).cloned() else {
            self.current_task_id = None;
            return;
        };

        let is_overdue = is_task_overdue(&task, now);
        let is_editing = self.editing_id == Some(id);
        let mood = if task.completed {
            CatMood::Happy
        } else if is_overdue || task.priority == Priority::High {
            CatMood::Hurry
        } else {
            CatMood::Sleep
        };

        let mut go_back = false;
        let mut toggle_req: Option<bool> = None;
        let mut snooze_req: Option<i64> = None;
        let mut edit_req = false;
        let mut delete_req = false;
        let mut commit_edit_req = false;
        let mut cancel_edit_req = false;
        let mut pick_image_req = false;
        let mut remove_image_req: Option<(u128, String)> = None;
        let mut open_target_req: Option<String> = None;
        let mut copy_text_req: Option<String> = None;
        let mut add_link_req: Option<(String, String)> = None;
        let mut remove_link_req: Option<u128> = None;
        let mut subtask_toggle: Option<(u128, bool)> = None;
        let mut subtask_delete: Option<u128> = None;
        let mut subtask_add: Option<String> = None;

        // Gather URLs written directly in the notepad (deduped against saved links)
        let saved_urls_lower: HashSet<String> = task
            .links
            .iter()
            .map(|l| l.url.to_ascii_lowercase())
            .collect();
        let auto_urls: Vec<String> = extract_urls_from_text(&self.notepad_text)
            .into_iter()
            .filter(|u| !saved_urls_lower.contains(&u.to_ascii_lowercase()))
            .collect();

        egui::ScrollArea::vertical()
            .id_salt("ongoing_notepad_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let card_fill = p.surface_container_lowest;
                let card_border = if is_editing {
                    Stroke::new(1.6_f32, p.primary)
                } else if is_overdue {
                    Stroke::new(1.3_f32, p.error)
                } else {
                    Stroke::new(1.0_f32, p.outline_variant)
                };

                Frame::NONE
                    .fill(card_fill)
                    .corner_radius(CornerRadius::same(18))
                    .stroke(card_border)
                    .shadow(p.card_shadow(false))
                    .inner_margin(Margin::same(16))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());

                        // Top action strip inside Ongoing notepad card
                        ui.horizontal(|ui| {
                            if tiny_chip(
                                ui,
                                "← Back",
                                p.surface_container_low,
                                p.on_surface_variant,
                                Stroke::new(1.0_f32, p.outline_variant),
                            )
                            .clicked()
                            {
                                go_back = true;
                            }

                            let (status_lbl, status_bg, status_fg) = if task.completed {
                                ("Done", p.success_container, p.success)
                            } else if is_overdue {
                                ("Overdue", p.error_container, p.on_error_container)
                            } else if task.priority == Priority::High {
                                ("High priority", p.error_container, p.on_error_container)
                            } else {
                                ("Ongoing", p.primary_container, p.on_primary_container)
                            };
                            pill_badge(ui, status_lbl, status_bg, status_fg);

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if icon_button(
                                    ui,
                                    Icon::Trash,
                                    28.0,
                                    p.error,
                                    p.error_container,
                                    card_fill,
                                    "Delete task",
                                )
                                .clicked()
                                {
                                    delete_req = true;
                                }
                                if !is_editing
                                    && icon_button(
                                        ui,
                                        Icon::Edit,
                                        28.0,
                                        p.on_surface_variant,
                                        p.surface_container,
                                        card_fill,
                                        "Edit task details",
                                    )
                                    .clicked()
                                {
                                    edit_req = true;
                                }
                            });
                        });

                        ui.add_space(12.0);

                        if is_editing {
                            let mut checked_val = task.completed;
                            let (save, cancel, toggled, deleted) = render_edit_card_body(
                                ui,
                                id,
                                &mut checked_val,
                                is_overdue || task.priority == Priority::High,
                                &mut self.editing_text,
                                &mut self.editing_notes,
                                &mut self.editing_due,
                                &mut self.editing_priority,
                                &mut self.editing_category,
                                &mut self.editing_recurrence,
                                &self.settings.custom_tags,
                                self.editing_error.as_deref(),
                                p,
                                card_fill,
                                time,
                            );
                            if deleted {
                                delete_req = true;
                            } else {
                                if toggled {
                                    toggle_req = Some(checked_val);
                                }
                                if save {
                                    commit_edit_req = true;
                                }
                                if cancel {
                                    cancel_edit_req = true;
                                }
                            }
                            return;
                        }

                        // Compact hero header: cat status button + vertically aligned title
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            let hero_cat_sz = 44.0_f32;
                            let mut checked_val = task.completed;
                            if cat_status_button(
                                ui,
                                &mut checked_val,
                                mood,
                                p,
                                hero_cat_sz,
                                time,
                            )
                            .changed()
                            {
                                toggle_req = Some(checked_val);
                            }
                            let title_w = ui.available_width().max(80.0);
                            let has_hero_badges = task.due_at.is_some()
                                || task.has_tag()
                                || task.recurrence != Recurrence::None
                                || is_overdue;
                            let title_sz = 17.5 * self.settings.font_scale;
                            let title_h = ui.fonts(|f| {
                                f.layout(
                                    task.text.clone(),
                                    FontId::new(title_sz, FontFamily::Proportional),
                                    p.on_surface,
                                    title_w,
                                )
                                .rect
                                .height()
                            });
                            let hero_top_pad = if !has_hero_badges {
                                ((hero_cat_sz - title_h) * 0.5).max(0.0)
                            } else {
                                2.0
                            };
                            ui.allocate_ui_with_layout(
                                Vec2::new(title_w, hero_cat_sz),
                                Layout::top_down(Align::LEFT),
                                |ui| {
                                    ui.set_width(title_w);
                                    if hero_top_pad > 0.0 {
                                        ui.add_space(hero_top_pad);
                                    }
                                    let title_rich = if task.completed {
                                        RichText::new(&task.text)
                                            .size(title_sz)
                                            .strong()
                                            .strikethrough()
                                            .color(p.muted)
                                    } else {
                                        RichText::new(&task.text)
                                            .size(title_sz)
                                            .strong()
                                            .color(p.on_surface)
                                    };
                                    ui.add(egui::Label::new(title_rich).wrap());

                                    if has_hero_badges {
                                        ui.add_space(3.0);
                                        ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(5.0, 3.0);
                                    if let Some(ref due_str) = task.due_at {
                                        let friendly = format_friendly_due(due_str, now);
                                        let (bg, fg, lbl) = if task.completed {
                                            (p.surface_container, p.muted, friendly)
                                        } else if is_overdue {
                                            (
                                                p.error_container,
                                                p.on_error_container,
                                                format!("Overdue · {friendly}"),
                                            )
                                        } else {
                                            (p.primary_container, p.on_primary_container, friendly)
                                        };
                                        pill_badge(ui, &lbl, bg, fg);
                                    }
                                    if task.has_tag() {
                                        let (c_bg, c_fg) = p.tag_colors_for_name(
                                            &task.category,
                                            &self.settings.custom_tags,
                                        );
                                        pill_badge(ui, &task.category, c_bg, c_fg);
                                    }
                                    if task.recurrence != Recurrence::None {
                                        pill_badge(
                                            ui,
                                            task.recurrence.short_label(),
                                            p.surface_container,
                                            p.on_surface_variant,
                                        );
                                    }
                                    if is_overdue {
                                        if tiny_chip(
                                            ui,
                                            "+15m",
                                            p.surface_container_low,
                                            p.on_surface,
                                            Stroke::new(1.0_f32, p.outline_variant),
                                        )
                                        .clicked()
                                        {
                                            snooze_req = Some(15);
                                        }
                                            if tiny_chip(
                                                ui,
                                                "+1h",
                                                p.surface_container_low,
                                                p.on_surface,
                                                Stroke::new(1.0_f32, p.outline_variant),
                                            )
                                            .clicked()
                                            {
                                                snooze_req = Some(60);
                                            }
                                        }
                                    });
                                    }
                                },
                            );
                        });

                        ui.add_space(12.0);

                        // Focus Timer / Stopwatch strip
                        let timer_is_this_task = self.timer_task_id == Some(id);
                        let clock_str = if timer_is_this_task {
                            self.timer_display_text()
                        } else {
                            match self.timer_countdown_secs {
                                Some(target) => format!("{:02}:00", target / 60),
                                None => "00:00".to_string(),
                            }
                        };
                        let running_here = self.timer_running && timer_is_this_task;
                        let done_here = self.timer_done && timer_is_this_task;
                        Frame::NONE
                            .fill(if done_here {
                                p.success_container
                            } else {
                                p.surface_container_low
                            })
                            .corner_radius(CornerRadius::same(13))
                            .stroke(Stroke::new(
                                1.0_f32,
                                if running_here {
                                    p.primary
                                } else if done_here {
                                    p.success
                                } else {
                                    p.outline_variant
                                },
                            ))
                            .inner_margin(Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 5.0);
                                    ui.label(
                                        RichText::new(clock_str)
                                            .font(FontId::new(19.0, FontFamily::Monospace))
                                            .strong()
                                            .color(if done_here {
                                                p.success
                                            } else if running_here {
                                                p.primary
                                            } else {
                                                p.on_surface
                                            }),
                                    );

                                    if tiny_chip(
                                        ui,
                                        if running_here { "Pause" } else { "Start" },
                                        if running_here {
                                            p.primary_container
                                        } else {
                                            p.primary
                                        },
                                        if running_here {
                                            p.on_primary_container
                                        } else {
                                            p.on_primary
                                        },
                                        Stroke::NONE,
                                    )
                                    .clicked()
                                    {
                                        if !timer_is_this_task {
                                            self.timer_task_id = Some(id);
                                            self.timer_elapsed_secs = 0.0;
                                            self.timer_done = false;
                                        } else if self.timer_done {
                                            self.timer_elapsed_secs = 0.0;
                                            self.timer_done = false;
                                        }
                                        self.timer_running = !self.timer_running;
                                        self.timer_last_tick = if self.timer_running {
                                            Some(Instant::now())
                                        } else {
                                            None
                                        };
                                    }

                                    if tiny_chip(
                                        ui,
                                        "Reset",
                                        p.surface_container_lowest,
                                        p.on_surface_variant,
                                        Stroke::new(1.0_f32, p.outline_variant),
                                    )
                                    .clicked()
                                    {
                                        self.timer_running = false;
                                        self.timer_last_tick = None;
                                        self.timer_elapsed_secs = 0.0;
                                        self.timer_done = false;
                                        self.timer_task_id = Some(id);
                                    }

                                    ui.add_space(2.0);
                                    for (lbl, target_opt) in [
                                        ("Stopwatch", None),
                                        ("15m", Some(15 * 60)),
                                        ("25m", Some(25 * 60)),
                                        ("45m", Some(45 * 60)),
                                    ] {
                                        let sel = self.timer_countdown_secs == target_opt;
                                        if tiny_chip(
                                            ui,
                                            lbl,
                                            if sel {
                                                p.primary_container
                                            } else {
                                                p.surface_container_lowest
                                            },
                                            if sel {
                                                p.on_primary_container
                                            } else {
                                                p.muted
                                            },
                                            Stroke::NONE,
                                        )
                                        .clicked()
                                        {
                                            self.timer_countdown_secs = target_opt;
                                            self.timer_running = false;
                                            self.timer_last_tick = None;
                                            self.timer_elapsed_secs = 0.0;
                                            self.timer_done = false;
                                            self.timer_task_id = Some(id);
                                        }
                                    }
                                });
                            });

                        ui.add_space(12.0);

                        // Notepad toolbar: + Image | + Link / YouTube | auto-save status & word count
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 5.0);
                            if assist_chip(ui, "+ Image", p)
                                .on_hover_text("Attach PNG, JPG, WEBP, GIF, or BMP (or drag & drop)")
                                .clicked()
                            {
                                pick_image_req = true;
                            }
                            if tiny_chip(
                                ui,
                                "+ Link / YouTube",
                                if self.show_add_link {
                                    p.primary
                                } else {
                                    p.primary_container
                                },
                                if self.show_add_link {
                                    p.on_primary
                                } else {
                                    p.on_primary_container
                                },
                                Stroke::NONE,
                            )
                            .on_hover_text("Embed a YouTube video or web link")
                            .clicked()
                            {
                                self.show_add_link = !self.show_add_link;
                                self.new_link_error = None;
                            }
                            if tiny_chip(
                                ui,
                                "Paste img",
                                p.surface_container,
                                p.on_surface_variant,
                                Stroke::NONE,
                            )
                            .on_hover_text("Paste screenshot from clipboard (Ctrl+V)")
                            .clicked()
                            {
                                paste_image_req = true;
                            }
                            for (lbl, token, wrap_bold, tip) in [
                                ("B", "**", true, "Bold selection (or insert **bold**)"),
                                ("•", "- ", false, "Insert bullet item at cursor"),
                                ("☐", "- [ ] ", false, "Insert checklist item at cursor"),
                                ("H", "# ", false, "Insert heading at cursor"),
                            ] {
                                if !self.notepad_preview
                                    && tiny_chip(
                                        ui,
                                        lbl,
                                        p.surface_container_lowest,
                                        p.on_surface_variant,
                                        Stroke::new(1.0_f32, p.outline_variant),
                                    )
                                    .on_hover_text(tip)
                                    .clicked()
                                {
                                    let new_range = apply_format_at_cursor(
                                        &mut self.notepad_text,
                                        self.notepad_cursor,
                                        token,
                                        wrap_bold,
                                    );
                                    self.notepad_cursor = Some(new_range);
                                    self.notepad_pending_cursor = Some(new_range);
                                    self.notepad_dirty_at = Some(Instant::now());
                                }
                            }

                            // Write | Preview toggle pill
                            let preview_lbl = if self.notepad_preview {
                                "Write"
                            } else {
                                "Preview"
                            };
                            if tiny_chip(
                                ui,
                                preview_lbl,
                                if self.notepad_preview {
                                    p.primary
                                } else {
                                    p.surface_container_lowest
                                },
                                if self.notepad_preview {
                                    p.on_primary
                                } else {
                                    p.primary
                                },
                                Stroke::new(1.0_f32, p.outline_variant),
                            )
                            .on_hover_text("Toggle rendered Markdown preview with clickable checkboxes")
                            .clicked()
                            {
                                self.notepad_preview = !self.notepad_preview;
                            }

                            let save_status = if self.notepad_dirty_at.is_some() {
                                ("Saving...", p.primary)
                            } else {
                                ("Saved ✓", p.success)
                            };
                            let words = self.notepad_text.split_whitespace().count();
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(format!("{words}w"))
                                        .size(11.0)
                                        .color(p.muted),
                                );
                                ui.label(semibold_text(save_status.0, 11.0, save_status.1));
                            });
                        });

                        // Inline + Link / YouTube bar
                        if self.show_add_link {
                            ui.add_space(7.0);
                            Frame::NONE
                                .fill(p.surface_container_low)
                                .corner_radius(CornerRadius::same(12))
                                .stroke(Stroke::new(1.0_f32, p.outline_variant))
                                .inner_margin(Margin::same(10))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.label(semibold_text(
                                        "Embed a YouTube or web link",
                                        11.5,
                                        p.on_surface_variant,
                                    ));
                                    ui.add_space(5.0);
                                    let full_w = (ui.available_width() - 16.0).max(120.0);
                                    Frame::NONE
                                        .fill(p.surface_container_lowest)
                                        .corner_radius(CornerRadius::same(9))
                                        .stroke(Stroke::new(1.0_f32, p.outline_variant))
                                        .inner_margin(Margin::symmetric(8, 5))
                                        .show(ui, |ui| {
                                            ui.add(
                                                egui::TextEdit::singleline(&mut self.new_link_url)
                                                    .hint_text(
                                                        RichText::new(
                                                            "https://youtu.be/... or any link",
                                                        )
                                                        .color(p.muted),
                                                    )
                                                    .font(FontId::new(
                                                        12.5,
                                                        FontFamily::Proportional,
                                                    ))
                                                    .desired_width(full_w)
                                                    .frame(false),
                                            );
                                        });
                                    ui.add_space(5.0);
                                    ui.horizontal(|ui| {
                                        let title_w = (ui.available_width() - 118.0).max(80.0);
                                        Frame::NONE
                                            .fill(p.surface_container_lowest)
                                            .corner_radius(CornerRadius::same(9))
                                            .stroke(Stroke::new(1.0_f32, p.outline_variant))
                                            .inner_margin(Margin::symmetric(8, 5))
                                            .show(ui, |ui| {
                                                let resp = ui.add(
                                                    egui::TextEdit::singleline(
                                                        &mut self.new_link_title,
                                                    )
                                                    .hint_text(
                                                        RichText::new("Optional label / title")
                                                            .color(p.muted),
                                                    )
                                                    .font(FontId::new(
                                                        12.0,
                                                        FontFamily::Proportional,
                                                    ))
                                                    .desired_width(title_w)
                                                    .frame(false),
                                                );
                                                if resp.lost_focus()
                                                    && ui.input(|i| i.key_pressed(Key::Enter))
                                                {
                                                    add_link_req = Some((
                                                        self.new_link_url.clone(),
                                                        self.new_link_title.clone(),
                                                    ));
                                                }
                                            });
                                        if tiny_chip(
                                            ui,
                                            "Embed",
                                            p.primary,
                                            p.on_primary,
                                            Stroke::NONE,
                                        )
                                        .clicked()
                                        {
                                            add_link_req = Some((
                                                self.new_link_url.clone(),
                                                self.new_link_title.clone(),
                                            ));
                                        }
                                        if tiny_chip(
                                            ui,
                                            "Cancel",
                                            p.surface_container,
                                            p.on_surface_variant,
                                            Stroke::NONE,
                                        )
                                        .clicked()
                                        {
                                            self.show_add_link = false;
                                            self.new_link_error = None;
                                        }
                                    });
                                    if let Some(ref err) = self.new_link_error {
                                        ui.add_space(4.0);
                                        ui.label(semibold_text(err, 11.0, p.error));
                                    }
                                });
                        }

                        // Distraction-free Notepad writing area (or live Markdown Preview)
                        ui.add_space(8.0);
                        Frame::NONE
                            .fill(if p.dark {
                                Color32::from_rgb(24, 27, 34)
                            } else {
                                Color32::from_rgb(252, 252, 249)
                            })
                            .corner_radius(CornerRadius::same(14))
                            .stroke(Stroke::new(1.0_f32, p.outline_variant))
                            .inner_margin(Margin::same(14))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                if self.notepad_preview {
                                    if render_markdown_preview(
                                        ui,
                                        &mut self.notepad_text,
                                        self.settings.font_scale,
                                        p,
                                    ) {
                                        self.notepad_dirty_at =
                                            Some(Instant::now() - Duration::from_secs(1));
                                    }
                                } else {
                                    let editor_id = egui::Id::new(("ongoing_notepad_editor", id));
                                    if let Some((ps, pe)) = self.notepad_pending_cursor.take() {
                                        let mut state = egui::TextEdit::load_state(ctx, editor_id)
                                            .unwrap_or_default();
                                        state.cursor.set_char_range(Some(
                                            egui::text::CCursorRange::two(
                                                egui::text::CCursor::new(ps),
                                                egui::text::CCursor::new(pe),
                                            ),
                                        ));
                                        state.store(ctx, editor_id);
                                        ctx.memory_mut(|m| m.request_focus(editor_id));
                                    }
                                    let output = egui::TextEdit::multiline(&mut self.notepad_text)
                                        .id(editor_id)
                                        .hint_text(
                                            RichText::new(
                                                "Start writing notes, drafts, or ideas...\nTip: Paste any URL or YouTube link here to embed it below, or press Ctrl+V / drag & drop an image.",
                                            )
                                            .color(p.muted),
                                        )
                                        .font(FontId::new(
                                            13.8 * self.settings.font_scale,
                                            FontFamily::Proportional,
                                        ))
                                        .desired_rows(9)
                                        .desired_width(ui.available_width())
                                        .frame(false)
                                        .show(ui);
                                    if let Some(cr) = output.cursor_range {
                                        self.notepad_cursor =
                                            Some((cr.primary.ccursor.index, cr.secondary.ccursor.index));
                                    }
                                    if output.response.changed() {
                                        self.notepad_dirty_at = Some(Instant::now());
                                    }
                                    if output.response.lost_focus()
                                        && self.notepad_dirty_at.is_some()
                                    {
                                        self.notepad_dirty_at =
                                            Some(Instant::now() - Duration::from_secs(1));
                                    }
                                }
                            });

                        // Embedded Links & YouTube cards (saved + auto-detected from notepad text)
                        if !task.links.is_empty() || !auto_urls.is_empty() {
                            ui.add_space(16.0);
                            ui.horizontal(|ui| {
                                ui.label(semibold_text(
                                    "Embedded Links & Videos",
                                    12.2,
                                    p.on_surface_variant,
                                ));
                                pill_badge(
                                    ui,
                                    &format!("{}", task.links.len() + auto_urls.len()),
                                    p.primary_container,
                                    p.on_primary_container,
                                );
                            });
                            ui.add_space(7.0);

                            for link in &task.links {
                                let (open_c, copy_c, rem_c) =
                                    if let Some(vid) = extract_youtube_id(&link.url) {
                                        let tex =
                                            self.notepad_assets.get_youtube_texture(ctx, &vid);
                                        render_youtube_embed_card(
                                            ui,
                                            &vid,
                                            &link.url,
                                            &link.title,
                                            true,
                                            tex.as_ref(),
                                            p,
                                        )
                                    } else {
                                        render_link_card(ui, &link.url, &link.title, true, p)
                                    };
                                if open_c {
                                    open_target_req = Some(link.url.clone());
                                }
                                if copy_c {
                                    copy_text_req = Some(link.url.clone());
                                }
                                if rem_c {
                                    remove_link_req = Some(link.id);
                                }
                                ui.add_space(7.0);
                            }

                            for url in &auto_urls {
                                let (open_c, copy_c, _) = if let Some(vid) = extract_youtube_id(url)
                                {
                                    let tex = self.notepad_assets.get_youtube_texture(ctx, &vid);
                                    render_youtube_embed_card(
                                        ui,
                                        &vid,
                                        url,
                                        "",
                                        false,
                                        tex.as_ref(),
                                        p,
                                    )
                                } else {
                                    render_link_card(ui, url, "", false, p)
                                };
                                if open_c {
                                    open_target_req = Some(url.clone());
                                }
                                if copy_c {
                                    copy_text_req = Some(url.clone());
                                }
                                ui.add_space(7.0);
                            }
                        }

                        // Attached Images gallery
                        if !task.images.is_empty() {
                            ui.add_space(12.0);
                            ui.horizontal(|ui| {
                                ui.label(semibold_text("Images", 12.2, p.on_surface_variant));
                                pill_badge(
                                    ui,
                                    &format!("{}", task.images.len()),
                                    p.surface_container,
                                    p.on_surface_variant,
                                );
                            });
                            ui.add_space(7.0);

                            for img in &task.images {
                                let tex = self.notepad_assets.get_image_texture(ctx, &img.file);
                                let full_path = get_attachments_dir().join(&img.file);
                                Frame::NONE
                                    .fill(p.surface_container_low)
                                    .corner_radius(CornerRadius::same(14))
                                    .stroke(Stroke::new(1.0_f32, p.outline_variant))
                                    .inner_margin(Margin::same(10))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        if let Some(handle) = tex {
                                            let [tw, th] = handle.size();
                                            let max_w = ui.available_width().max(120.0);
                                            let scale = (max_w / (tw.max(1) as f32))
                                                .min(260.0 / (th.max(1) as f32))
                                                .min(1.0);
                                            let draw_size =
                                                Vec2::new(tw as f32 * scale, th as f32 * scale);
                                            let resp = ui
                                                .add(
                                                    egui::Image::new((handle.id(), draw_size))
                                                        .corner_radius(CornerRadius::same(10))
                                                        .sense(Sense::click()),
                                                )
                                                .on_hover_cursor(CursorIcon::PointingHand)
                                                .on_hover_text("Click to open full image");
                                            if resp.clicked()
                                                && is_allowed_image_filename(&img.file)
                                            {
                                                open_target_req =
                                                    Some(full_path.to_string_lossy().to_string());
                                            }
                                        } else {
                                            ui.label(
                                                RichText::new(format!(
                                                    "Could not preview {}",
                                                    img.name
                                                ))
                                                .size(12.0)
                                                .color(p.error),
                                            );
                                        }
                                        ui.add_space(6.0);
                                        ui.horizontal(|ui| {
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(&img.name)
                                                        .size(11.5)
                                                        .color(p.on_surface_variant),
                                                )
                                                .truncate(),
                                            );
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    if tiny_chip(
                                                        ui,
                                                        "Remove",
                                                        p.error_container,
                                                        p.on_error_container,
                                                        Stroke::NONE,
                                                    )
                                                    .clicked()
                                                    {
                                                        remove_image_req =
                                                            Some((img.id, img.file.clone()));
                                                    }
                                                    if tiny_chip(
                                                        ui,
                                                        "Open",
                                                        p.surface_container_lowest,
                                                        p.primary,
                                                        Stroke::new(1.0_f32, p.outline_variant),
                                                    )
                                                    .clicked()
                                                        && is_allowed_image_filename(&img.file)
                                                    {
                                                        open_target_req = Some(
                                                            full_path
                                                                .to_string_lossy()
                                                                .to_string(),
                                                        );
                                                    }
                                                },
                                            );
                                        });
                                    });
                                ui.add_space(7.0);
                            }
                        }

                        // Subtasks Checklist (always available inside Ongoing notepad)
                        let (sub_done, sub_total) = task.subtask_counts();
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            ui.label(semibold_text("Checklist", 12.2, p.on_surface_variant));
                            if sub_total > 0 {
                                let (sbg, sfg) = if sub_done == sub_total {
                                    (p.success_container, p.success)
                                } else {
                                    (p.surface_container, p.on_surface_variant)
                                };
                                pill_badge(ui, &format!("{sub_done}/{sub_total}"), sbg, sfg);
                            }
                        });
                        ui.add_space(6.0);

                        for sub in &task.subtasks {
                            ui.horizontal(|ui| {
                                let mut sc = sub.completed;
                                if ui.checkbox(&mut sc, "").changed() {
                                    subtask_toggle = Some((sub.id, sc));
                                }
                                let txt = if sub.completed {
                                    RichText::new(&sub.text)
                                        .size(13.0 * self.settings.font_scale)
                                        .strikethrough()
                                        .color(p.muted)
                                } else {
                                    RichText::new(&sub.text)
                                        .size(13.0 * self.settings.font_scale)
                                        .color(p.on_surface)
                                };
                                ui.add(egui::Label::new(txt).wrap());
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if icon_button(
                                        ui,
                                        Icon::Close,
                                        20.0,
                                        p.muted,
                                        p.error_container,
                                        card_fill,
                                        "Remove subtask",
                                    )
                                    .clicked()
                                    {
                                        subtask_delete = Some(sub.id);
                                    }
                                });
                            });
                            ui.add_space(3.0);
                        }

                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            let input_w = (ui.available_width() - 62.0).max(100.0);
                            Frame::NONE
                                .fill(p.surface_container_low)
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(Margin::symmetric(10, 6))
                                .show(ui, |ui| {
                                    let resp = ui.add(
                                        egui::TextEdit::singleline(&mut self.current_subtask_draft)
                                            .hint_text(
                                                RichText::new("Add a subtask step...")
                                                    .color(p.muted),
                                            )
                                            .font(FontId::new(12.5, FontFamily::Proportional))
                                            .desired_width(input_w - 20.0)
                                            .frame(false),
                                    );
                                    if resp.lost_focus()
                                        && ui.input(|i| i.key_pressed(Key::Enter))
                                    {
                                        let t = self.current_subtask_draft.trim().to_string();
                                        if !t.is_empty() {
                                            subtask_add = Some(t);
                                        }
                                    }
                                });
                            if tiny_chip(
                                ui,
                                "Add",
                                p.primary_container,
                                p.on_primary_container,
                                Stroke::NONE,
                            )
                            .clicked()
                            {
                                let t = self.current_subtask_draft.trim().to_string();
                                if !t.is_empty() {
                                    subtask_add = Some(t);
                                }
                            }
                        });
                    });
            });

        // Apply deferred actions cleanly
        if pick_image_req {
            let hwnd = self
                .shared
                .lock()
                .map(|s| s.hwnd.load(Ordering::Relaxed))
                .unwrap_or(0);
            if let Some(chosen) = win_util::pick_image_file(hwnd) {
                self.attach_image_from_path(id, &chosen);
            }
        }
        if paste_image_req {
            if let Ok(mut cb) = arboard::Clipboard::new() {
                if let Ok(img) = cb.get_image() {
                    let img_id = next_id();
                    match save_rgba_image_into_attachments(
                        img.width,
                        img.height,
                        img.bytes.as_ref(),
                        id,
                        img_id,
                    ) {
                        Ok(saved) => {
                            if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                                t.images.push(saved);
                                t.updated_at = now_epoch_ms();
                            }
                            self.persist_tasks();
                            self.show_toast("Pasted image attached", None);
                        }
                        Err(err) => self.show_toast(err, None),
                    }
                }
            }
        }
        if let Some((img_id, file)) = remove_image_req {
            if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                t.images.retain(|im| im.id != img_id);
                t.updated_at = now_epoch_ms();
            }
            self.notepad_assets.evict_image(&file);
            delete_attachment_file(&file);
            self.persist_tasks();
            self.show_toast("Image removed", None);
        }
        if let Some((raw_url, raw_title)) = add_link_req {
            match normalize_url(&raw_url) {
                Some(url) => {
                    if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                        t.links.push(TaskLink {
                            id: next_id(),
                            url,
                            title: raw_title.trim().to_string(),
                        });
                        t.updated_at = now_epoch_ms();
                    }
                    self.new_link_url.clear();
                    self.new_link_title.clear();
                    self.new_link_error = None;
                    self.show_add_link = false;
                    self.persist_tasks();
                    self.show_toast("Link embedded", None);
                }
                None => {
                    self.new_link_error =
                        Some("Enter a valid URL (e.g. https://youtu.be/...)".to_string());
                }
            }
        }
        if let Some(link_id) = remove_link_req {
            if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                t.links.retain(|l| l.id != link_id);
                t.updated_at = now_epoch_ms();
            }
            self.persist_tasks();
            self.show_toast("Link removed", None);
        }
        if let Some(target) = open_target_req {
            if is_safe_web_url(&target) {
                win_util::open_url_or_file(&target);
            } else {
                let att_canon = std::fs::canonicalize(get_attachments_dir()).ok();
                let tgt_canon = std::fs::canonicalize(&target).ok();
                let file_ok = PathBuf::from(&target)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(is_allowed_image_filename);
                if file_ok {
                    if let (Some(base), Some(full)) = (att_canon, tgt_canon) {
                        if full.starts_with(&base) {
                            win_util::open_url_or_file(&full.to_string_lossy());
                        }
                    }
                }
            }
        }
        if let Some(text) = copy_text_req {
            ctx.copy_text(text);
            self.show_toast("Link copied", None);
        }
        if go_back {
            self.flush_notepad_save();
            if self.editing_id == Some(id) {
                self.cancel_edit();
            }
            self.active_tab = AppTab::Tasks;
        }
        if let Some((sid, sc)) = subtask_toggle {
            if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                if let Some(s) = t.subtasks.iter_mut().find(|s| s.id == sid) {
                    s.completed = sc;
                    t.updated_at = now_epoch_ms();
                }
            }
            self.persist_tasks();
        }
        if let Some(sid) = subtask_delete {
            if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                t.subtasks.retain(|s| s.id != sid);
                t.updated_at = now_epoch_ms();
            }
            self.persist_tasks();
        }
        if let Some(text) = subtask_add {
            if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                t.subtasks.push(Subtask {
                    id: next_id(),
                    text,
                    completed: false,
                });
                t.updated_at = now_epoch_ms();
            }
            self.current_subtask_draft.clear();
            self.persist_tasks();
        }
        if let Some(checked) = toggle_req {
            self.toggle_task(ctx, id, checked, now);
        }
        if let Some(mins) = snooze_req {
            if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                t.due_at = Some(
                    (now + ChronoDuration::minutes(mins))
                        .format(DUE_FORMAT)
                        .to_string(),
                );
                t.notified = false;
                t.updated_at = now_epoch_ms();
                self.persist_tasks();
            }
        }
        if commit_edit_req {
            self.commit_active_edit();
        }
        if cancel_edit_req {
            self.cancel_edit();
        }
        if edit_req {
            if let Some(t) = self.tasks.iter().find(|t| t.id == id).cloned() {
                self.begin_edit(&t);
            }
        }
        if delete_req {
            self.delete_task(id);
        }
    }

    fn commit_active_edit(&mut self) {
        let Some(id) = self.editing_id else {
            return;
        };
        let new_due = match parse_optional_due(&self.editing_due) {
            Ok(val) => val,
            Err(msg) => {
                self.editing_error = Some(msg);
                return;
            }
        };

        if let Some(task) = self.tasks.iter_mut().find(|t| t.id == id) {
            let trimmed = self.editing_text.trim();
            if !trimmed.is_empty() {
                task.text = trimmed.to_string();
            }
            if task.due_at != new_due {
                task.due_at = new_due;
                task.notified = false;
            }
            task.priority = self.editing_priority;
            task.category = self.editing_category.clone();
            task.recurrence = self.editing_recurrence;
            task.notes = self.editing_notes.trim().to_string();
            task.updated_at = now_epoch_ms();
            if self.current_task_id == Some(id) {
                self.notepad_text = task.notes.clone();
                self.notepad_dirty_at = None;
        self.notepad_preview = false;
        self.notepad_cursor = None;
        self.notepad_pending_cursor = None;
            }
        }

        self.persist_tasks();
        self.cancel_edit();
    }
}

// ============================================================================
// Inline Edit Card
// ============================================================================

#[allow(clippy::too_many_arguments)]
fn render_edit_card_body(
    ui: &mut egui::Ui,
    task_id: u128,
    checked: &mut bool,
    urgent: bool,
    editing_text: &mut String,
    editing_notes: &mut String,
    editing_due: &mut String,
    editing_priority: &mut Priority,
    editing_category: &mut String,
    editing_recurrence: &mut Recurrence,
    custom_tags: &[CustomTag],
    editing_error: Option<&str>,
    p: &M3Palette,
    card_fill: Color32,
    time: f64,
) -> (bool, bool, bool, bool) {
    let mut save = false;
    let mut cancel = false;
    let mut toggled = false;
    let mut deleted = false;

    ui.horizontal(|ui| {
        let mood = if *checked {
            CatMood::Happy
        } else if urgent {
            CatMood::Hurry
        } else {
            CatMood::Sleep
        };
        if cat_status_button(ui, checked, mood, p, 30.0, time).changed() {
            toggled = true;
        }
        ui.add_space(4.0);
        let edit_w = (ui.available_width() - 20.0).max(60.0);
        Frame::NONE
            .fill(p.surface_container_low)
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.set_width(edit_w);
                let resp = ui.add(
                    egui::TextEdit::singleline(editing_text)
                        .font(FontId::new(13.5, FontFamily::Proportional))
                        .desired_width(ui.available_width())
                        .frame(false),
                );
                if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    save = true;
                }
            });
    });

    ui.add_space(5.0);
    Frame::NONE
        .fill(p.surface_container_low)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.set_width((ui.available_width() - 16.0).max(60.0));
            ui.add(
                egui::TextEdit::singleline(editing_notes)
                    .hint_text(RichText::new("Notes (optional)...").color(p.muted))
                    .font(FontId::new(12.0, FontFamily::Proportional))
                    .desired_width(ui.available_width())
                    .frame(false),
            );
        });

    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
        Frame::NONE
            .fill(p.surface_container_low)
            .corner_radius(CornerRadius::same(9))
            .inner_margin(Margin::symmetric(7, 4))
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::singleline(editing_due)
                        .hint_text(RichText::new("YYYY-MM-DD HH:MM").color(p.muted))
                        .font(FontId::monospace(11.0))
                        .desired_width(126.0)
                        .frame(false),
                );
            });

        egui::ComboBox::from_id_salt(("edit_prio", task_id))
            .width(68.0)
            .selected_text(semibold_text(
                editing_priority.label(),
                11.0,
                p.priority_color(*editing_priority),
            ))
            .show_ui(ui, |ui| {
                for pr in [Priority::High, Priority::Medium, Priority::Low] {
                    ui.selectable_value(editing_priority, pr, pr.full_label());
                }
            });

        let tag_label = if editing_category.is_empty() {
            "No tag"
        } else {
            editing_category.as_str()
        };
        egui::ComboBox::from_id_salt(("edit_cat", task_id))
            .width(82.0)
            .selected_text(semibold_text(tag_label, 11.0, p.on_surface_variant))
            .show_ui(ui, |ui| {
                ui.selectable_value(editing_category, String::new(), "No tag");
                for tag in custom_tags {
                    ui.selectable_value(editing_category, tag.name.clone(), &tag.name);
                }
            });

        egui::ComboBox::from_id_salt(("edit_rec", task_id))
            .width(82.0)
            .selected_text(semibold_text(
                editing_recurrence.label(),
                11.0,
                p.on_surface_variant,
            ))
            .show_ui(ui, |ui| {
                for rec in [
                    Recurrence::None,
                    Recurrence::Daily,
                    Recurrence::Weekdays,
                    Recurrence::Weekly,
                ] {
                    ui.selectable_value(editing_recurrence, rec, rec.label());
                }
            });
    });

    if let Some(err) = editing_error {
        ui.add_space(4.0);
        Frame::NONE
            .fill(p.error_container)
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.label(semibold_text(err, 11.0, p.on_error_container));
            });
    }

    ui.add_space(5.0);
    ui.horizontal(|ui| {
        if icon_button(
            ui,
            Icon::Trash,
            28.0,
            p.error,
            p.error_container,
            card_fill,
            "Delete task",
        )
        .clicked()
        {
            deleted = true;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if primary_pill_button(ui, "Save", 58.0, 26.0, p).clicked() {
                save = true;
            }
            let cancel_btn = egui::Button::new(semibold_text(
                "Cancel",
                11.5,
                p.on_surface_variant,
            ))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(13))
            .min_size(Vec2::new(50.0, 26.0));
            if ui
                .add(cancel_btn)
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
                || ui.input(|i| i.key_pressed(Key::Escape))
            {
                cancel = true;
            }
        });
    });

    (save, cancel, toggled, deleted)
}

// ============================================================================
// Calendar Picker & Shared Widgets
// ============================================================================

fn render_date_picker(
    ui: &mut egui::Ui,
    picker: &mut DatePickerState,
    p: &M3Palette,
) -> Option<String> {
    let mut confirmed = None;
    let month_name = NaiveDate::from_ymd_opt(picker.year, picker.month, 1)
        .map(|d| d.format("%B %Y").to_string())
        .unwrap_or_default();

    Frame::NONE
        .fill(p.surface_container_low)
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if tiny_chip(ui, "<", p.surface_container_lowest, p.on_surface, Stroke::NONE)
                    .clicked()
                {
                    if picker.month == 1 {
                        picker.month = 12;
                        picker.year -= 1;
                    } else {
                        picker.month -= 1;
                    }
                    picker.selected_day = picker
                        .selected_day
                        .min(days_in_month(picker.year, picker.month));
                }
                ui.label(semibold_text(&month_name, 12.5, p.on_surface));
                if tiny_chip(ui, ">", p.surface_container_lowest, p.on_surface, Stroke::NONE)
                    .clicked()
                {
                    if picker.month == 12 {
                        picker.month = 1;
                        picker.year += 1;
                    } else {
                        picker.month += 1;
                    }
                    picker.selected_day = picker
                        .selected_day
                        .min(days_in_month(picker.year, picker.month));
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if primary_pill_button(ui, "Set", 50.0, 24.0, p).clicked() {
                        confirmed = Some(picker.formatted());
                    }
                    ui.add_space(4.0);
                    ui.add(
                        egui::DragValue::new(&mut picker.minute)
                            .range(0..=59)
                            .fixed_decimals(0)
                            .suffix("m"),
                    );
                    ui.label(RichText::new(":").color(p.muted));
                    ui.add(
                        egui::DragValue::new(&mut picker.hour)
                            .range(0..=23)
                            .fixed_decimals(0)
                            .suffix("h"),
                    );
                });
            });

            ui.add_space(6.0);
            let first = NaiveDate::from_ymd_opt(picker.year, picker.month, 1).unwrap();
            let offset = first.weekday().num_days_from_monday() as usize;
            let total_days = days_in_month(picker.year, picker.month) as usize;
            let today = Local::now().naive_local().date();

            egui::Grid::new("cal_grid")
                .spacing(Vec2::new(4.0, 3.0))
                .show(ui, |ui| {
                    for hdr in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"] {
                        ui.centered_and_justified(|ui| {
                            ui.label(RichText::new(hdr).size(10.5).color(p.muted));
                        });
                    }
                    ui.end_row();

                    let mut cell = 0usize;
                    while cell < offset + total_days {
                        for _ in 0..7 {
                            if cell < offset || cell >= offset + total_days {
                                ui.label("");
                            } else {
                                let day = (cell - offset + 1) as u32;
                                let is_sel = picker.selected_day == day;
                                let is_today = today.year() == picker.year
                                    && today.month() == picker.month
                                    && today.day() == day;
                                let (bg, fg) = if is_sel {
                                    (p.primary, p.on_primary)
                                } else if is_today {
                                    (p.primary_container, p.on_primary_container)
                                } else {
                                    (Color32::TRANSPARENT, p.on_surface)
                                };
                                let btn = egui::Button::new(semibold_text(
                                    &day.to_string(),
                                    11.0,
                                    fg,
                                ))
                                .fill(bg)
                                .stroke(Stroke::NONE)
                                .corner_radius(CornerRadius::same(8))
                                .min_size(Vec2::new(28.0, 22.0));
                                if ui
                                    .add(btn)
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    picker.selected_day = day;
                                }
                            }
                            cell += 1;
                        }
                        ui.end_row();
                    }
                });
        });

    confirmed
}

fn primary_pill_button(
    ui: &mut egui::Ui,
    label: &str,
    width: f32,
    height: f32,
    p: &M3Palette,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    if ui.is_rect_visible(rect) {
        let fill = if response.hovered() || response.is_pointer_button_down_on() {
            p.primary_hover
        } else {
            p.primary
        };
        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::same((height * 0.5) as u8), fill);
        let galley = painter.layout_no_wrap(
            label.to_owned(),
            FontId::new(12.5, FontFamily::Name("semibold".into())),
            p.on_primary,
        );
        painter.galley(rect.center() - galley.size() * 0.5, galley, p.on_primary);
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

fn segmented_tab(
    ui: &mut egui::Ui,
    current: &mut Filter,
    value: Filter,
    label: &str,
    p: &M3Palette,
) {
    let selected = *current == value;
    let (bg, fg, border) = if selected {
        (
            p.surface_container_lowest,
            p.on_surface,
            Stroke::new(0.8_f32, p.outline_variant),
        )
    } else {
        (Color32::TRANSPARENT, p.on_surface_variant, Stroke::NONE)
    };
    let btn = egui::Button::new(semibold_text(label, 11.5, fg))
        .fill(bg)
        .stroke(border)
        .corner_radius(CornerRadius::same(12))
        .min_size(Vec2::new(40.0, 22.0));
    if ui
        .add(btn)
        .on_hover_cursor(CursorIcon::PointingHand)
        .clicked()
    {
        *current = value;
    }
}

fn assist_chip(ui: &mut egui::Ui, label: &str, p: &M3Palette) -> egui::Response {
    tiny_chip(
        ui,
        label,
        p.primary_container,
        p.on_primary_container,
        Stroke::NONE,
    )
}

fn tiny_chip(
    ui: &mut egui::Ui,
    label: &str,
    bg: Color32,
    fg: Color32,
    border: Stroke,
) -> egui::Response {
    let btn = egui::Button::new(semibold_text(label, 11.0, fg))
        .fill(bg)
        .stroke(border)
        .corner_radius(CornerRadius::same(10))
        .min_size(Vec2::new(0.0, 22.0));
    ui.add(btn).on_hover_cursor(CursorIcon::PointingHand)
}

fn pill_badge(ui: &mut egui::Ui, text: &str, bg: Color32, fg: Color32) {
    Frame::NONE
        .fill(bg)
        .corner_radius(CornerRadius::same(9))
        .inner_margin(Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(semibold_text(text, 10.8, fg));
        });
}

fn cat_status_button(
    ui: &mut egui::Ui,
    checked: &mut bool,
    mood: CatMood,
    p: &M3Palette,
    size_px: f32,
    time: f64,
) -> egui::Response {
    let (rect, mut response) = ui.allocate_exact_size(Vec2::splat(size_px), Sense::click());
    if response.clicked() {
        *checked = !*checked;
        response.mark_changed();
    }

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let center = rect.center();
        let half = size_px * 0.5;

        let (halo, body, ear_inner, ink, accent, tip) = match mood {
            CatMood::Happy => (
                p.success_container,
                if p.dark {
                    Color32::from_rgb(186, 232, 200)
                } else {
                    Color32::from_rgb(208, 240, 218)
                },
                Color32::from_rgb(244, 143, 177),
                Color32::from_rgb(20, 62, 38),
                p.success,
                "Happy (done) — click to reopen",
            ),
            CatMood::Sleep => (
                p.primary_container,
                if p.dark {
                    Color32::from_rgb(176, 190, 214)
                } else {
                    Color32::from_rgb(218, 228, 246)
                },
                Color32::from_rgb(235, 178, 196),
                Color32::from_rgb(28, 42, 68),
                p.primary,
                "Sleeping (undone) — click to complete",
            ),
            CatMood::Active => (
                p.primary_container,
                if p.dark {
                    Color32::from_rgb(228, 236, 252)
                } else {
                    p.primary_container
                },
                Color32::from_rgb(244, 143, 177),
                Color32::from_rgb(18, 42, 86),
                p.primary,
                "Active task — click to complete",
            ),
            CatMood::Hurry => (
                p.error_container,
                p.error,
                Color32::from_rgb(252, 200, 208),
                Color32::from_rgb(56, 12, 12),
                p.error,
                "Hurry! Overdue or high priority — click to complete",
            ),
        };

        if response.hovered() {
            painter.circle_filled(center, half, halo);
        } else {
            painter.circle_filled(center, half * 0.9, halo.gamma_multiply(0.55));
        }

        paint_cat_face(
            painter,
            rect.shrink(size_px * 0.09),
            mood,
            body,
            ear_inner,
            ink,
            accent,
            time,
        );
        response = response.on_hover_text(tip);
    }

    response.on_hover_cursor(CursorIcon::PointingHand)
}

// ============================================================================
// Background Worker (Tray + Wake + Reminders + Morning Digest)
// ============================================================================

fn spawn_background_worker(
    shared: Arc<Mutex<SharedState>>,
    stop: Arc<AtomicBool>,
    wake_event_raw: isize,
    ctx: egui::Context,
) {
    thread::spawn(move || {
        let menu_rx = MenuEvent::receiver();
        let tray_rx = TrayIconEvent::receiver();
        let mut last_check = Instant::now() - Duration::from_secs(10);

        let restore_window = |shared: &Arc<Mutex<SharedState>>, ctx: &egui::Context| {
            if let Ok(s) = shared.lock() {
                win_util::show_and_focus(s.hwnd.load(Ordering::Relaxed));
            }
            ctx.request_repaint();
        };

        while !stop.load(Ordering::Relaxed) {
            if win_util::poll_wake_event(wake_event_raw) {
                restore_window(&shared, &ctx);
            }

            while let Ok(ev) = menu_rx.try_recv() {
                match ev.id.0.as_str() {
                    "open" => restore_window(&shared, &ctx),
                    "quit" => {
                        let hwnd = if let Ok(mut s) = shared.lock() {
                            s.quit_requested = true;
                            s.hwnd.load(Ordering::Relaxed)
                        } else {
                            0
                        };
                        win_util::request_close(hwnd);
                        ctx.request_repaint();

                        // eframe 0.31 needs a follow-up WM_CLOSE / repaint to finish exiting
                        // cleanly (especially when the window is hidden in the tray).
                        let stop_retry = Arc::clone(&stop);
                        let shared_retry = Arc::clone(&shared);
                        let ctx_retry = ctx.clone();
                        thread::spawn(move || {
                            for attempt in 0..10 {
                                thread::sleep(Duration::from_millis(120));
                                if stop_retry.load(Ordering::Relaxed) {
                                    return;
                                }
                                let h = shared_retry
                                    .lock()
                                    .map(|s| s.hwnd.load(Ordering::Relaxed))
                                    .unwrap_or(0);
                                if attempt >= 3 {
                                    win_util::request_close_wake(h);
                                } else {
                                    win_util::request_close(h);
                                }
                                ctx_retry.request_repaint();
                            }
                        });
                    }
                    _ => {}
                }
            }

            while let Ok(ev) = tray_rx.try_recv() {
                let should_open = matches!(
                    ev,
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } | TrayIconEvent::DoubleClick {
                        button: MouseButton::Left,
                        ..
                    }
                );
                if should_open {
                    restore_window(&shared, &ctx);
                }
            }

            if last_check.elapsed() >= Duration::from_secs(5) {
                last_check = Instant::now();
                let now = Local::now().naive_local();
                let today_str = now.date().format(DATE_FORMAT).to_string();
                let mut due_notifications = Vec::new();
                let mut digest_msg: Option<String> = None;

                if let Ok(mut s) = shared.lock() {
                    let mut dirty = false;
                    let enabled = s.notifications_enabled;

                    for task in &mut s.tasks {
                        if task.completed || task.notified {
                            continue;
                        }
                        if let Some(ref due_str) = task.due_at {
                            if let Ok(due_dt) = NaiveDateTime::parse_from_str(due_str, DUE_FORMAT) {
                                if now >= due_dt {
                                    if enabled {
                                        due_notifications.push(task.text.clone());
                                    }
                                    task.notified = true;
                                    dirty = true;
                                }
                            }
                        }
                    }

                    // Optional daily morning digest notification
                    if enabled
                        && s.morning_digest_enabled
                        && chrono::Timelike::hour(&now) >= s.morning_digest_hour
                        && s.last_digest_date.as_deref() != Some(&today_str)
                    {
                        let active = s.tasks.iter().filter(|t| !t.completed).count();
                        let overdue = s.tasks.iter().filter(|t| is_task_overdue(t, now)).count();
                        digest_msg = Some(if active == 0 {
                            "Good morning! All tasks are done.".to_string()
                        } else if overdue > 0 {
                            format!("{overdue} hurry & {active} active tasks waiting today!")
                        } else {
                            format!("Good morning! {active} active tasks waiting today.")
                        });
                        s.last_digest_date = Some(today_str.clone());
                        s.settings_snapshot.last_digest_date = Some(today_str);
                        save_settings_to_disk(&s.settings_path, &s.settings_snapshot);
                        s.settings_version += 1;
                    }

                    if dirty {
                        save_tasks_to_disk(&s.save_path, &s.tasks);
                        s.version += 1;
                        ctx.request_repaint();
                    }
                }

                for text in due_notifications {
                    send_notification("Task Due!", &text);
                }
                if let Some(msg) = digest_msg {
                    send_notification("Tasks — Daily Digest", &msg);
                }
            }

            thread::sleep(Duration::from_millis(100));
        }
    });
}

// ============================================================================
// Helpers
// ============================================================================

fn build_auto_launcher(exe_path: Option<&str>, start_minimized: bool) -> Option<AutoLaunch> {
    let exe = exe_path?;
    let mut b = AutoLaunchBuilder::new();
    b.set_app_name(APP_NAME).set_app_path(exe);
    if start_minimized {
        b.set_args(&["--minimized"]);
    }
    b.build().ok()
}

fn spawn_recurrence_if_needed(task: &Task, now: NaiveDateTime) -> Option<(Task, String)> {
    if task.recurrence == Recurrence::None {
        return None;
    }
    let next_due = task.recurrence.next_due(task.due_at.as_deref());
    let msg = match &next_due {
        Some(d) => format!(
            "Done! Next {} scheduled for {}",
            task.recurrence.short_label(),
            format_friendly_due(d, now)
        ),
        None => "Done! Next recurring task added".to_string(),
    };
    Some((
        Task {
            id: next_id(),
            text: task.text.clone(),
            completed: false,
            due_at: next_due,
            notified: false,
            priority: task.priority,
            category: task.category.clone(),
            recurrence: task.recurrence,
            notes: task.notes.clone(),
            subtasks: task
                .subtasks
                .iter()
                .map(|s| Subtask {
                    id: next_id(),
                    text: s.text.clone(),
                    completed: false,
                })
                .collect(),
            images: Vec::new(),
            links: Vec::new(),
            updated_at: now_epoch_ms(),
        },
        msg,
    ))
}

fn next_id() -> u128 {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let seq = SEQ.fetch_add(1, Ordering::Relaxed) as u128;
    (nanos & !0xFFFF) | (seq & 0xFFFF)
}

/// Byte-exact refresh guarantees new app icons always update on upgrade.
fn ensure_notification_identity() {
    let data_dir = get_data_dir();
    let _ = std::fs::create_dir_all(&data_dir);
    let icon_path = data_dir.join("tasks.ico");
    let up_to_date = std::fs::read(&icon_path).ok().as_deref() == Some(APP_ICON_ICO);
    if !up_to_date {
        let _ = std::fs::write(&icon_path, APP_ICON_ICO);
    }
    let icon_str = icon_path.to_string_lossy().to_string();
    win_util::register_app_user_model_id(APP_USER_MODEL_ID, "Tasks", &icon_str);
}

fn send_notification(title: &str, body: &str) {
    let res = Notification::new()
        .app_id(APP_USER_MODEL_ID)
        .summary(title)
        .body(body)
        .show();
    if res.is_err() {
        let _ = Notification::new().summary(title).body(body).show();
    }
}

fn main() -> eframe::Result<()> {
    // Bind taskbar button, shortcut, and toast notifications to the same AUMID
    win_util::set_process_app_id(APP_USER_MODEL_ID);

    let start_minimized_arg = std::env::args().any(|a| a == "--minimized");

    let Some(single_instance) = win_util::acquire_single_instance(!start_minimized_arg) else {
        return Ok(());
    };

    ensure_notification_identity();

    let settings = load_settings(&get_data_dir().join("settings.json"));
    let (rgba, width, height) = build_app_icon_rgba(settings.accent);
    let initial_size = if settings.mini_mode {
        [320.0, 290.0]
    } else {
        [560.0, 740.0]
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(initial_size)
            .with_min_inner_size([290.0, 230.0])
            .with_title("Tasks")
            .with_icon(Arc::new(IconData {
                rgba,
                width,
                height,
            })),
        ..Default::default()
    };

    let mut guard_slot = Some(single_instance);
    eframe::run_native(
        "Tasks",
        options,
        Box::new(move |cc| Ok(Box::new(TodoApp::new(cc, start_minimized_arg, guard_slot.take())))),
    )
}
