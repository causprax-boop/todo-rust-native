// Hide the extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod icons;
mod model;
mod theme;
mod win_util;

use auto_launch::{AutoLaunch, AutoLaunchBuilder};
use chrono::{Datelike, Duration as ChronoDuration, Local, NaiveDate, NaiveDateTime, NaiveTime};
use eframe::egui::{
    self, Align, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Frame, IconData, Key,
    Layout, Margin, Pos2, Rect, RichText, Sense, Shadow, Stroke, Vec2, ViewportCommand,
};
use icons::{
    build_app_icon_rgba, icon_button, paint_brand_badge, paint_check_large, paint_clock_icon,
    paint_grip_dots, paint_icon, Icon,
};
use model::{
    days_in_month, export_backup, format_friendly_due, get_data_dir, is_task_overdue,
    load_settings, load_tasks, parse_optional_due, preset_today_18, preset_tomorrow_9,
    save_settings_to_disk, save_tasks_to_disk, AccentColor, Category, Filter, Priority,
    Recurrence, SortOrder, Task, TaskStatus, UiSettings, APP_NAME, DUE_FORMAT,
};
use notify_rust::Notification;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use theme::{bold_text, install_modern_fonts, semibold_text, M3Palette};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

const IN_PROGRESS_WIP_LIMIT: usize = 4;
const APP_USER_MODEL_ID: &str = "Tasks.RustTodo";
const APP_ICON_ICO: &[u8] = include_bytes!("../installer/tasks.ico");

// ============================================================================
// Shared Background State (Reminders + System Tray)
// ============================================================================

struct SharedState {
    tasks: Vec<Task>,
    notifications_enabled: bool,
    save_path: PathBuf,
    quit_requested: bool,
    hwnd: AtomicIsize,
    version: u64,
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
// Main Application Struct (Zero-Clone Local Cache)
// ============================================================================

struct TodoApp {
    // Local cache avoids locking/cloning Vec<Task> on every frame
    tasks: Vec<Task>,
    settings: UiSettings,
    palette: M3Palette,
    seen_version: u64,

    shared: Arc<Mutex<SharedState>>,
    settings_path: PathBuf,
    auto_launch_path: Option<String>,
    autostart_enabled: bool,

    // Keep tray icon & single-instance lock alive for the lifetime of the app
    _tray_icon: Option<TrayIcon>,
    _single_instance: Option<win_util::SingleInstanceGuard>,
    stop_bg: Arc<AtomicBool>,

    // Composer state
    new_task_text: String,
    new_due_text: String,
    new_priority: Priority,
    new_category: Category,
    new_recurrence: Recurrence,
    new_notes: String,
    show_composer_notes: bool,
    composer_expanded_board: bool,
    picker: DatePickerState,
    input_error: Option<String>,

    // View / Filter state
    filter: Filter,
    category_filter: Option<Category>,
    search_query: String,
    search_focus_requested: bool,
    sort_order: SortOrder,

    // Inline editing state
    editing_id: Option<u128>,
    editing_text: String,
    editing_due: String,
    editing_status: TaskStatus,
    editing_priority: Priority,
    editing_category: Category,
    editing_recurrence: Recurrence,
    editing_notes: String,
    editing_error: Option<String>,

    // UI overlays
    show_settings: bool,
    toast: Option<Toast>,
    pending_hide_on_start: bool,

    // Kanban state
    dragging_task_id: Option<u128>,
    kanban_quick_add_col: Option<TaskStatus>,
    kanban_quick_add_text: String,
    kanban_quick_add_needs_focus: bool,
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
        palette.apply(&cc.egui_ctx);

        if settings.notifications_enabled {
            let active_count = tasks
                .iter()
                .filter(|t| t.effective_status() != TaskStatus::Done)
                .count();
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

        // System tray setup
        let menu_open = MenuItem::with_id("open", "Open Tasks", true, None);
        let menu_quit = MenuItem::with_id("quit", "Quit", true, None);
        let tray_menu = Menu::new();
        let _ = tray_menu.append(&menu_open);
        let _ = tray_menu.append(&PredefinedMenuItem::separator());
        let _ = tray_menu.append(&menu_quit);

        let (rgba, w, h) = build_app_icon_rgba(settings.accent);
        let tray_icon = tray_icon::Icon::from_rgba(rgba, w, h).ok().and_then(|icon| {
            TrayIconBuilder::new()
                .with_tooltip("Tasks — Rust To-Do")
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
        let wake_event_raw = single_instance
            .as_ref()
            .map(|g| g.wake_event_raw())
            .unwrap_or(0);

        let shared = Arc::new(Mutex::new(SharedState {
            tasks: tasks.clone(),
            notifications_enabled: settings.notifications_enabled,
            save_path,
            quit_requested: false,
            hwnd: AtomicIsize::new(raw_hwnd),
            version: 0,
        }));

        let stop_bg = Arc::new(AtomicBool::new(false));
        spawn_background_worker(
            Arc::clone(&shared),
            Arc::clone(&stop_bg),
            wake_event_raw,
            cc.egui_ctx.clone(),
        );

        Self {
            tasks,
            settings,
            palette,
            seen_version: 0,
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
            new_category: Category::None,
            new_recurrence: Recurrence::None,
            new_notes: String::new(),
            show_composer_notes: false,
            composer_expanded_board: false,
            picker: DatePickerState::from_now(),
            input_error: None,
            filter: Filter::All,
            category_filter: None,
            search_query: String::new(),
            search_focus_requested: false,
            sort_order: SortOrder::Manual,
            editing_id: None,
            editing_text: String::new(),
            editing_due: String::new(),
            editing_status: TaskStatus::Todo,
            editing_priority: Priority::Medium,
            editing_category: Category::None,
            editing_recurrence: Recurrence::None,
            editing_notes: String::new(),
            editing_error: None,
            show_settings: false,
            toast: None,
            pending_hide_on_start,
            dragging_task_id: None,
            kanban_quick_add_col: None,
            kanban_quick_add_text: String::new(),
            kanban_quick_add_needs_focus: false,
        }
    }

    /// Pulls changes only if the background reminder worker bumped `version`.
    fn sync_from_background(&mut self) {
        if let Ok(state) = self.shared.lock() {
            if state.version != self.seen_version {
                self.tasks = state.tasks.clone();
                self.seen_version = state.version;
            }
        }
    }

    /// Atomically persists `self.tasks` and syncs the background worker snapshot.
    fn persist_tasks(&mut self) {
        if let Ok(mut state) = self.shared.lock() {
            save_tasks_to_disk(&state.save_path, &self.tasks);
            state.tasks = self.tasks.clone();
            state.version += 1;
            self.seen_version = state.version;
        }
    }

    fn update_settings(&mut self, ctx: &egui::Context, f: impl FnOnce(&mut UiSettings)) {
        let prev_dark = self.settings.dark_mode;
        let prev_accent = self.settings.accent;
        f(&mut self.settings);
        save_settings_to_disk(&self.settings_path, &self.settings);

        if let Ok(mut state) = self.shared.lock() {
            state.notifications_enabled = self.settings.notifications_enabled;
        }
        if prev_dark != self.settings.dark_mode || prev_accent != self.settings.accent {
            self.palette = M3Palette::from_config(self.settings.dark_mode, self.settings.accent);
            self.palette.apply(ctx);
        }
    }

    fn set_view_mode(&mut self, ctx: &egui::Context, kanban: bool) {
        if self.settings.kanban_view == kanban {
            return;
        }
        self.dragging_task_id = None;
        self.kanban_quick_add_col = None;
        self.composer_expanded_board = false;
        self.update_settings(ctx, |s| s.kanban_view = kanban);

        let hwnd = self
            .shared
            .lock()
            .map(|s| s.hwnd.load(Ordering::Relaxed))
            .unwrap_or(0);
        let (target_w, target_h) = if kanban {
            (1080.0, 720.0)
        } else {
            (560.0, 740.0)
        };
        win_util::set_window_size(hwnd, target_w, target_h, ctx.pixels_per_point());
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
        self.editing_status = task.effective_status();
        self.editing_priority = task.priority;
        self.editing_category = task.category;
        self.editing_recurrence = task.recurrence;
        self.editing_notes = task.notes.clone();
        self.editing_error = None;
    }

    fn cancel_edit(&mut self) {
        self.editing_id = None;
        self.editing_error = None;
    }

    fn add_task(&mut self) {
        let text = self.new_task_text.trim().to_string();
        if text.is_empty() {
            return;
        }
        let due_at = match parse_optional_due(&self.new_due_text) {
            Ok(val) => val,
            Err(msg) => {
                self.input_error = Some(msg);
                return;
            }
        };
        self.input_error = None;

        let task = Task {
            id: next_id(),
            text: text.clone(),
            completed: false,
            status: Some(TaskStatus::Todo),
            due_at: due_at.clone(),
            notified: false,
            priority: self.new_priority,
            category: self.new_category,
            recurrence: self.new_recurrence,
            notes: self.new_notes.trim().to_string(),
        };

        self.tasks.insert(0, task);
        self.persist_tasks();

        self.new_task_text.clear();
        self.new_due_text.clear();
        self.new_notes.clear();
        self.new_recurrence = Recurrence::None;
        self.show_composer_notes = false;
        self.picker.open = false;

        if self.settings.notifications_enabled {
            let body = match due_at {
                Some(due) => format!("{text} (due {due})"),
                None => text,
            };
            send_notification("Task added", &body);
        }
    }

    fn move_task(
        &mut self,
        id: u128,
        target_status: TaskStatus,
        before_id: Option<u128>,
        now: NaiveDateTime,
        silent_same_col: bool,
    ) {
        let Some(src_idx) = self.tasks.iter().position(|t| t.id == id) else {
            return;
        };
        let mut task = self.tasks.remove(src_idx);
        let old_status = task.effective_status();
        let status_changed = old_status != target_status;

        if status_changed {
            task.set_status(target_status);
        }

        // Compute target insertion slot in `self.tasks`
        let insert_idx = if let Some(bid) = before_id.filter(|&b| b != id) {
            self.tasks
                .iter()
                .position(|t| t.id == bid)
                .unwrap_or(self.tasks.len())
        } else if !status_changed && silent_same_col {
            // Dropped onto the same column without targeting a card -> restore original position
            src_idx.min(self.tasks.len())
        } else {
            0
        };

        let mut toast_msg = None;
        let mut spawned = None;
        if status_changed {
            if old_status != TaskStatus::Done && target_status == TaskStatus::Done {
                if let Some((next_task, msg)) = spawn_recurrence_if_needed(&task, now) {
                    spawned = Some(next_task);
                    toast_msg = Some(msg);
                }
            }
            if toast_msg.is_none() {
                toast_msg = Some(format!("Moved to {}", target_status.label()));
            }
        }

        self.tasks.insert(insert_idx.min(self.tasks.len()), task);
        if let Some(next_t) = spawned {
            self.tasks.insert(0, next_t);
        }
        self.persist_tasks();
        if let Some(m) = toast_msg {
            self.show_toast(m, None);
        }
    }

    fn delete_task(&mut self, id: u128) {
        if let Some(pos) = self.tasks.iter().position(|t| t.id == id) {
            let removed = self.tasks.remove(pos);
            if self.editing_id == Some(id) {
                self.cancel_edit();
            }
            if self.dragging_task_id == Some(id) {
                self.dragging_task_id = None;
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
            self.persist_tasks();
            self.show_toast(
                format!(
                    "Cleared {removed_count} completed task{}",
                    if removed_count == 1 { "" } else { "s" }
                ),
                None,
            );
        }
    }
}

impl Drop for TodoApp {
    fn drop(&mut self) {
        self.stop_bg.store(true, Ordering::Relaxed);
    }
}

// ============================================================================
// UI Rendering
// ============================================================================

impl eframe::App for TodoApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.sync_from_background();

        // Hide window on first frame when launched with --minimized
        if self.pending_hide_on_start {
            self.pending_hide_on_start = false;
            if let Ok(s) = self.shared.lock() {
                win_util::hide_to_tray(s.hwnd.load(Ordering::Relaxed));
            }
        }

        // Handle close-to-tray gracefully via direct Win32 SW_HIDE
        if ctx.input(|i| i.viewport().close_requested()) {
            let (quit_requested, hwnd) = self
                .shared
                .lock()
                .map(|s| (s.quit_requested, s.hwnd.load(Ordering::Relaxed)))
                .unwrap_or((false, 0));
            if self.settings.close_to_tray && !quit_requested && self._tray_icon.is_some() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                win_util::hide_to_tray(hwnd);
            }
        }

        // Keyboard shortcuts: Ctrl+B toggles List/Board, Ctrl+K / Ctrl+F focuses Search
        let (toggle_board, focus_search) = ctx.input(|i| {
            (
                i.modifiers.ctrl && i.key_pressed(Key::B),
                i.modifiers.ctrl && (i.key_pressed(Key::K) || i.key_pressed(Key::F)),
            )
        });
        if toggle_board {
            self.set_view_mode(ctx, !self.settings.kanban_view);
        }
        if focus_search {
            self.search_focus_requested = true;
        }

        // Expire toast banners
        if let Some(ref toast) = self.toast {
            if Instant::now() >= toast.expires_at {
                self.toast = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        }

        let p = self.palette;
        let now = Local::now().naive_local();

        // Single O(n) pass for header/footer counts
        let mut total = 0usize;
        let mut completed = 0usize;
        let mut overdue_count = 0usize;
        let mut has_categorized = self.category_filter.is_some();
        for t in &self.tasks {
            total += 1;
            if t.completed {
                completed += 1;
            } else if is_task_overdue(t, now) {
                overdue_count += 1;
            }
            if t.category != Category::None {
                has_categorized = true;
            }
        }
        let active = total - completed;

        // Footer panel + floating Undo toast
        egui::TopBottomPanel::bottom("footer")
            .frame(
                Frame::NONE
                    .fill(p.surface)
                    .inner_margin(Margin::symmetric(22, 9)),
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
                                    if let Some((idx, restored)) = toast.undo_task {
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
                                            let at = idx.min(self.tasks.len());
                                            self.tasks.insert(at, restored);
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
                        format!("{overdue_count} overdue  ·  Ctrl+B Board  ·  Ctrl+K Search")
                    } else if self.settings.close_to_tray && self._tray_icon.is_some() {
                        "Tray active  ·  Ctrl+B Board  ·  Ctrl+K Search".to_string()
                    } else {
                        "Saved safely  ·  Ctrl+B Board  ·  Ctrl+K Search".to_string()
                    };
                    let color = if overdue_count > 0 { p.error } else { p.muted };
                    ui.label(RichText::new(status).size(11.3).color(color));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(now.format("%a, %b %e").to_string())
                                .size(11.3)
                                .color(p.muted),
                        );
                    });
                });
            });

        // Top Navigation Bar — clearly separates To-Do List and Kanban Board workspaces
        egui::TopBottomPanel::top("workspace_nav")
            .frame(
                Frame::NONE
                    .fill(p.surface_container_lowest)
                    .inner_margin(Margin::symmetric(20, 10))
                    .stroke(Stroke::new(1.0_f32, p.divider)),
            )
            .show_separator_line(false)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (logo_rect, _) =
                        ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
                    paint_brand_badge(ui.painter(), logo_rect, p.primary, p.on_primary);
                    ui.add_space(2.0);
                    ui.label(bold_text("Tasks", 18.0, p.on_surface));
                    ui.add_space(12.0);

                    // Distinct workspace tabs: To-Do List | Kanban Board
                    Frame::NONE
                        .fill(p.surface_container_low)
                        .corner_radius(CornerRadius::same(16))
                        .inner_margin(Margin::same(3))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                if view_tab(ui, "To-Do List", !self.settings.kanban_view, &p)
                                    .on_hover_text("Dedicated To-Do List workspace (Ctrl+B)")
                                    .clicked()
                                {
                                    self.set_view_mode(ctx, false);
                                }
                                if view_tab(ui, "Kanban Board", self.settings.kanban_view, &p)
                                    .on_hover_text("Dedicated Kanban Board workspace (Ctrl+B)")
                                    .clicked()
                                {
                                    self.set_view_mode(ctx, true);
                                }
                            });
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
                            p.surface_container_lowest,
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
                            p.surface_container_lowest,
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
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(p.surface).inner_margin(Margin {
                left: 20,
                right: 20,
                top: 14,
                bottom: 4,
            }))
            .show(ctx, |ui| {
                // Settings card (shared across both workspaces)
                if self.show_settings {
                    self.render_settings_card(ui, ctx, &p);
                    ui.add_space(12.0);
                }

                let query_lower = self.search_query.trim().to_lowercase();

                if self.settings.kanban_view {
                    // ========================================================
                    // WORKSPACE 2: Dedicated Full-Height Kanban Board
                    // ========================================================
                    ui.horizontal(|ui| {
                        ui.label(bold_text("Board", 20.0, p.on_surface));
                        ui.add_space(4.0);
                        pill_badge(
                            ui,
                            &format!("{active} active · {completed} done"),
                            p.surface_container_low,
                            p.on_surface_variant,
                        );

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let new_card_lbl = if self.composer_expanded_board {
                                "Close"
                            } else {
                                "+  New Card"
                            };
                            if primary_pill_button(ui, new_card_lbl, 96.0, 32.0, &p).clicked() {
                                self.composer_expanded_board = !self.composer_expanded_board;
                            }

                            ui.add_space(6.0);
                            egui::ComboBox::from_id_salt("board_sort_order")
                                .width(104.0)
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

                            ui.add_space(6.0);
                            Frame::NONE
                                .fill(p.surface_container_lowest)
                                .corner_radius(CornerRadius::same(13))
                                .stroke(Stroke::new(1.0_f32, p.outline_variant))
                                .inner_margin(Margin::symmetric(10, 5))
                                .show(ui, |ui| {
                                    ui.set_width(180.0);
                                    ui.horizontal(|ui| {
                                        let (ic_rect, _) = ui.allocate_exact_size(
                                            Vec2::splat(15.0),
                                            Sense::hover(),
                                        );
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
                                            22.0
                                        };
                                        let sr = ui.add(
                                            egui::TextEdit::singleline(&mut self.search_query)
                                                .hint_text(
                                                    RichText::new("Search board...")
                                                        .color(p.muted),
                                                )
                                                .font(FontId::new(12.5, FontFamily::Proportional))
                                                .desired_width(
                                                    (ui.available_width() - clear_space).max(60.0),
                                                )
                                                .frame(false),
                                        );
                                        if self.search_focus_requested {
                                            self.search_focus_requested = false;
                                            sr.request_focus();
                                        }
                                        if !self.search_query.is_empty()
                                            && icon_button(
                                                ui,
                                                Icon::Close,
                                                18.0,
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
                        });
                    });

                    // Optional expanded card creator when "+ New Card" clicked
                    if self.composer_expanded_board {
                        ui.add_space(10.0);
                        self.render_composer_card(ui, now, false, &p);
                        if let Some(ref err) = self.input_error {
                            ui.add_space(6.0);
                            Frame::NONE
                                .fill(p.error_container)
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(Margin::symmetric(12, 7))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.label(semibold_text(err, 12.0, p.on_error_container));
                                });
                        }
                    }

                    // Tag chips row if any tags exist
                    if has_categorized {
                        ui.add_space(8.0);
                        self.render_category_chips(ui, &p);
                    }

                    ui.add_space(12.0);
                    self.render_kanban_board(ui, ctx, now, &query_lower, &p);
                } else {
                    // ========================================================
                    // WORKSPACE 1: Dedicated Clean To-Do List
                    // ========================================================
                    ui.horizontal(|ui| {
                        ui.label(bold_text("To-Do List", 20.0, p.on_surface));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let subtitle = if total == 0 {
                                "Organize your day".to_string()
                            } else if active == 0 {
                                "All caught up!".to_string()
                            } else {
                                format!("{active} active  ·  {completed} of {total} done")
                            };
                            ui.label(
                                RichText::new(subtitle)
                                    .size(12.5)
                                    .color(p.on_surface_variant),
                            );
                        });
                    });

                    // Thin progress bar
                    ui.add_space(8.0);
                    let progress = if total == 0 {
                        0.0_f32
                    } else {
                        completed as f32 / total as f32
                    };
                    let (bar_rect, _) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 5.0),
                        Sense::hover(),
                    );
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

                    ui.add_space(12.0);

                    // Full To-Do Composer
                    self.render_composer_card(ui, now, false, &p);

                    if let Some(ref err) = self.input_error {
                        ui.add_space(8.0);
                        Frame::NONE
                            .fill(p.error_container)
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::symmetric(12, 7))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(semibold_text(err, 12.0, p.on_error_container));
                            });
                    }

                    ui.add_space(12.0);

                    // Search + Sort row
                    ui.horizontal(|ui| {
                        let sort_w = 112.0_f32;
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

                        egui::ComboBox::from_id_salt("list_sort_order")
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

                    ui.add_space(9.0);
                    ui.horizontal(|ui| {
                        Frame::NONE
                            .fill(p.surface_container_low)
                            .corner_radius(CornerRadius::same(16))
                            .inner_margin(Margin::same(3))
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

                        if completed > 0 {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let clear_done = egui::Button::new(semibold_text(
                                    "Clear done",
                                    12.0,
                                    p.error,
                                ))
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE)
                                .corner_radius(CornerRadius::same(12))
                                .min_size(Vec2::new(0.0, 26.0));
                                if ui
                                    .add(clear_done)
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    self.clear_completed();
                                }
                            });
                        }
                    });

                    if has_categorized {
                        ui.add_space(7.0);
                        self.render_category_chips(ui, &p);
                    }

                    ui.add_space(10.0);
                    self.render_task_list(ui, now, total, &query_lower, &p);
                }
            });
    }
}

// ============================================================================
// Settings & Composer Sections
// ============================================================================

impl TodoApp {
    fn render_category_chips(&mut self, ui: &mut egui::Ui, p: &M3Palette) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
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
            for cat in [
                Category::Work,
                Category::Personal,
                Category::Study,
                Category::Errands,
            ] {
                let selected = self.category_filter == Some(cat);
                let (c_bg, c_fg) = p.category_colors(cat);
                let (bg, fg, border) = if selected {
                    (c_bg, c_fg, Stroke::new(1.2_f32, c_fg))
                } else {
                    (
                        p.surface_container_lowest,
                        p.on_surface_variant,
                        Stroke::new(1.0_f32, p.outline_variant),
                    )
                };
                if tiny_chip(ui, cat.label(), bg, fg, border).clicked() {
                    self.category_filter = if selected { None } else { Some(cat) };
                }
            }
        });
    }

    fn render_settings_card(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: &M3Palette) {
        Frame::NONE
            .fill(p.surface_container_lowest)
            .corner_radius(CornerRadius::same(18))
            .stroke(Stroke::new(1.0_f32, p.outline_variant))
            .shadow(p.card_shadow(false))
            .inner_margin(Margin::symmetric(16, 12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(semibold_text("Settings", 14.5, p.on_surface));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(
                            ui,
                            Icon::Close,
                            24.0,
                            p.muted,
                            p.surface_container,
                            p.surface_container_lowest,
                            "Close settings",
                        )
                        .clicked()
                        {
                            self.show_settings = false;
                        }
                    });
                });

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Accent color")
                            .size(12.5)
                            .color(p.on_surface_variant),
                    );
                    ui.add_space(6.0);
                    for accent in AccentColor::ALL {
                        let color = M3Palette::accent_swatch(accent);
                        let selected = self.settings.accent == accent;
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                        if selected {
                            ui.painter().circle_stroke(
                                rect.center(),
                                11.5,
                                Stroke::new(2.0_f32, p.on_surface),
                            );
                        }
                        ui.painter()
                            .circle_filled(rect.center(), if selected { 8.2 } else { 9.5 }, color);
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
                    let mut startup = self.autostart_enabled;
                    if ui.checkbox(&mut startup, "Launch at startup").changed() {
                        let start_min = self.settings.start_minimized;
                        self.sync_autostart(startup, start_min);
                    }

                    let mut start_min = self.settings.start_minimized;
                    if ui
                        .checkbox(&mut start_min, "Start minimized to tray")
                        .changed()
                    {
                        self.update_settings(ctx, |s| s.start_minimized = start_min);
                        if self.autostart_enabled {
                            self.sync_autostart(true, start_min);
                        }
                    }

                    let mut close_tray = self.settings.close_to_tray;
                    if ui.checkbox(&mut close_tray, "Close to tray").changed() {
                        self.update_settings(ctx, |s| s.close_to_tray = close_tray);
                    }

                    let mut notif = self.settings.notifications_enabled;
                    if ui.checkbox(&mut notif, "Notifications").changed() {
                        self.update_settings(ctx, |s| s.notifications_enabled = notif);
                    }
                });

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if assist_chip(ui, "Test notification", p).clicked() {
                        send_notification("Tasks", "Notifications are now branded as Tasks!");
                        self.show_toast("Test notification sent", None);
                    }
                    if assist_chip(ui, "Export JSON backup", p).clicked() {
                        match export_backup(&self.tasks) {
                            Ok(path) => {
                                let name = path
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or("backup.json");
                                self.show_toast(format!("Backup saved: {name}"), None);
                            }
                            Err(err) => {
                                self.show_toast(format!("Backup failed: {err}"), None);
                            }
                        }
                    }
                    ui.label(
                        RichText::new("v0.4.1  ·  Atomic JSON saves")
                            .size(11.5)
                            .color(p.muted),
                    );
                });
            });
    }

    fn render_composer_card(
        &mut self,
        ui: &mut egui::Ui,
        now: NaiveDateTime,
        compact: bool,
        p: &M3Palette,
    ) {
        let show_details = !compact || self.composer_expanded_board;

        Frame::NONE
            .fill(p.surface_container_lowest)
            .corner_radius(CornerRadius::same(18))
            .stroke(Stroke::new(1.0_f32, p.outline_variant))
            .shadow(p.card_shadow(false))
            .inner_margin(Margin::symmetric(14, if show_details { 12 } else { 9 }))
            .show(ui, |ui| {
                let inner_w = ui.available_width();
                let btn_w = 78.0_f32;
                let opt_w = if compact { 70.0_f32 } else { 0.0_f32 };
                let input_w = (inner_w - btn_w - opt_w - if compact { 18.0 } else { 10.0 }).max(120.0);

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
                                        RichText::new("What needs to get done?").color(p.muted),
                                    )
                                    .font(FontId::new(14.0, FontFamily::Proportional))
                                    .desired_width(ui.available_width())
                                    .frame(false),
                            );
                            task_edit_id = Some(resp.id);
                            if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                                enter_pressed = true;
                            }
                        });

                    if compact {
                        let lbl = if self.composer_expanded_board {
                            "Less"
                        } else {
                            "Options"
                        };
                        if tiny_chip(
                            ui,
                            lbl,
                            if self.composer_expanded_board {
                                p.primary_container
                            } else {
                                p.surface_container_low
                            },
                            if self.composer_expanded_board {
                                p.on_primary_container
                            } else {
                                p.on_surface_variant
                            },
                            Stroke::NONE,
                        )
                        .clicked()
                        {
                            self.composer_expanded_board = !self.composer_expanded_board;
                        }
                    }

                    if primary_pill_button(ui, "+  Add", btn_w, 34.0, p).clicked() || enter_pressed
                    {
                        self.add_task();
                        if let Some(id) = task_edit_id {
                            ui.memory_mut(|m| m.request_focus(id));
                        }
                    }
                });

                if !show_details {
                    return;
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

                ui.add_space(8.0);
                let (div_rect, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                ui.painter()
                    .rect_filled(div_rect, CornerRadius::ZERO, p.divider);
                ui.add_space(7.0);

                ui.horizontal(|ui| {
                    let (clock_rect, _) =
                        ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                    paint_clock_icon(ui.painter(), clock_rect, p.on_surface_variant);

                    let due_resp = ui.add_sized(
                        [146.0, 24.0],
                        egui::TextEdit::singleline(&mut self.new_due_text)
                            .hint_text(RichText::new("YYYY-MM-DD HH:MM").color(p.muted))
                            .font(FontId::monospace(11.8))
                            .margin(Margin::symmetric(2, 3))
                            .frame(false),
                    );
                    if due_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        self.add_task();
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
                    ui.add_space(8.0);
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
                        .width(86.0)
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

                    egui::ComboBox::from_id_salt("new_category")
                        .width(92.0)
                        .selected_text(semibold_text(
                            self.new_category.label(),
                            11.5,
                            p.on_surface_variant,
                        ))
                        .show_ui(ui, |ui| {
                            for cat in Category::ALL {
                                ui.selectable_value(&mut self.new_category, cat, cat.label());
                            }
                        });

                    egui::ComboBox::from_id_salt("new_recurrence")
                        .width(96.0)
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
// Kanban Board (Drag-and-Drop Reorder + Grip Handle + WIP + Snooze)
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

    fn matches_search_and_cat(task: &Task, cat_filter: Option<Category>, query: &str) -> bool {
        let cat_ok = match cat_filter {
            Some(cat) => task.category == cat,
            None => true,
        };
        if !cat_ok {
            return false;
        }
        query.is_empty()
            || task.text.to_lowercase().contains(query)
            || task.notes.to_lowercase().contains(query)
            || task.category.label().to_lowercase().contains(query)
    }

    fn render_kanban_board(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        now: NaiveDateTime,
        query: &str,
        p: &M3Palette,
    ) {
        let gap = 12.0_f32;
        let total_w = ui.available_width();
        let total_h = ui.available_height().max(260.0);
        let col_w = ((total_w - gap * 2.0) / 3.0).max(170.0);

        let pointer_pos = ctx.pointer_interact_pos();
        let pointer_released = ctx.input(|i| i.pointer.any_released());
        let is_dragging = self.dragging_task_id.is_some();

        if is_dragging {
            ctx.set_cursor_icon(CursorIcon::Grabbing);
        }

        // Pre-partition matching indices per column in a single O(n) pass
        let mut columns: [Vec<usize>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        for (i, t) in self.tasks.iter().enumerate() {
            if Self::matches_search_and_cat(t, self.category_filter, query) {
                let c = match t.effective_status() {
                    TaskStatus::Todo => 0,
                    TaskStatus::InProgress => 1,
                    TaskStatus::Done => 2,
                };
                columns[c].push(i);
            }
        }
        for col in &mut columns {
            self.sorted_indices(col);
        }

        let mut col_rects = [Rect::NOTHING; 3];
        let mut drop_target: Option<(TaskStatus, Option<u128>)> = None;

        // Deferred mutations so we never fight borrow checker
        let mut move_req: Option<(u128, TaskStatus, Option<u128>, bool)> = None;
        let mut snooze_req: Option<(u128, i64)> = None;
        let mut edit_req: Option<u128> = None;
        let mut delete_req: Option<u128> = None;
        let mut clear_done_req = false;
        let mut quick_add_req: Option<(TaskStatus, String)> = None;
        let mut commit_edit_req = false;
        let mut cancel_edit_req = false;
        let mut edit_check_toggle: Option<(u128, bool)> = None;

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;

            for (col_idx, status) in TaskStatus::ALL.iter().copied().enumerate() {
                let col_indices = &columns[col_idx];
                let count = col_indices.len();

                let dot_color = match status {
                    TaskStatus::Todo => p.primary,
                    TaskStatus::InProgress => p.warning,
                    TaskStatus::Done => p.success,
                };

                let prev_col_id = ui.make_persistent_id(("kanban_col_rect", col_idx));
                let prev_rect: Option<Rect> = ui.data(|d| d.get_temp(prev_col_id));
                let hovered_col = is_dragging
                    && pointer_pos.is_some_and(|pos| prev_rect.is_some_and(|r| r.contains(pos)));

                let col_fill = if hovered_col {
                    p.surface_container
                } else {
                    p.surface_container_low
                };
                let col_border = if hovered_col {
                    Stroke::new(2.0_f32, p.primary)
                } else {
                    Stroke::new(1.0_f32, p.outline_variant)
                };

                let col_resp = Frame::NONE
                    .fill(col_fill)
                    .corner_radius(CornerRadius::same(18))
                    .stroke(col_border)
                    .inner_margin(Margin::symmetric(10, 10))
                    .show(ui, |ui| {
                        ui.set_width((col_w - 20.0).max(150.0));
                        ui.set_min_height((total_h - 24.0).max(200.0));

                        // Colored top accent bar on each Kanban column
                        let (stripe_rect, _) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 3.5),
                            Sense::hover(),
                        );
                        ui.painter()
                            .rect_filled(stripe_rect, CornerRadius::same(2), dot_color);
                        ui.add_space(6.0);

                        // Column Header
                        ui.horizontal(|ui| {
                            let (dot_rect, _) =
                                ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                            ui.painter().circle_filled(dot_rect.center(), 4.5, dot_color);
                            ui.label(semibold_text(status.label(), 13.5, p.on_surface));
                            pill_badge(
                                ui,
                                &count.to_string(),
                                p.surface_container_lowest,
                                p.on_surface_variant,
                            );

                            // WIP limit warning badge on In Progress
                            if status == TaskStatus::InProgress && count >= IN_PROGRESS_WIP_LIMIT {
                                pill_badge(
                                    ui,
                                    "WIP",
                                    p.warning_container,
                                    p.on_warning_container,
                                );
                            }

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if status == TaskStatus::Done {
                                    if count > 0
                                        && tiny_chip(
                                            ui,
                                            "Clear",
                                            Color32::TRANSPARENT,
                                            p.error,
                                            Stroke::NONE,
                                        )
                                        .on_hover_text("Clear all completed tasks")
                                        .clicked()
                                    {
                                        clear_done_req = true;
                                    }
                                } else if tiny_chip(
                                    ui,
                                    "+",
                                    p.surface_container_lowest,
                                    p.primary,
                                    Stroke::new(1.0_f32, p.outline_variant),
                                )
                                .on_hover_text("Quick-add to this column")
                                .clicked()
                                {
                                    if self.kanban_quick_add_col == Some(status) {
                                        self.kanban_quick_add_col = None;
                                    } else {
                                        self.kanban_quick_add_col = Some(status);
                                        self.kanban_quick_add_text.clear();
                                        self.kanban_quick_add_needs_focus = true;
                                    }
                                }
                            });
                        });

                        // Quick-add input inside column (focuses once on open)
                        if self.kanban_quick_add_col == Some(status) {
                            ui.add_space(6.0);
                            Frame::NONE
                                .fill(p.surface_container_lowest)
                                .corner_radius(CornerRadius::same(12))
                                .stroke(Stroke::new(1.4_f32, p.primary))
                                .inner_margin(Margin::symmetric(8, 6))
                                .show(ui, |ui| {
                                    let resp = ui.add(
                                        egui::TextEdit::singleline(&mut self.kanban_quick_add_text)
                                            .hint_text(
                                                RichText::new("Task title... (Enter)")
                                                    .color(p.muted),
                                            )
                                            .font(FontId::new(12.5, FontFamily::Proportional))
                                            .desired_width(ui.available_width())
                                            .frame(false),
                                    );
                                    if self.kanban_quick_add_needs_focus {
                                        self.kanban_quick_add_needs_focus = false;
                                        resp.request_focus();
                                    }
                                    if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
                                    {
                                        let trimmed = self.kanban_quick_add_text.trim().to_string();
                                        if !trimmed.is_empty() {
                                            quick_add_req = Some((status, trimmed));
                                        } else {
                                            self.kanban_quick_add_col = None;
                                        }
                                    }
                                    if ui.input(|i| i.key_pressed(Key::Escape)) {
                                        self.kanban_quick_add_col = None;
                                        self.kanban_quick_add_text.clear();
                                    }
                                });
                        }

                        ui.add_space(8.0);

                        // Scrollable cards in column
                        egui::ScrollArea::vertical()
                            .id_salt(("kanban_scroll", col_idx))
                            .max_height((total_h - 80.0).max(160.0))
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let clip = ui.clip_rect();
                                let mut chosen_before: Option<u128> = None;
                                let mut indicator_y: Option<f32> = None;

                                if col_indices.is_empty() {
                                    Frame::NONE
                                        .fill(if hovered_col {
                                            p.primary_container
                                        } else {
                                            Color32::TRANSPARENT
                                        })
                                        .corner_radius(CornerRadius::same(12))
                                        .stroke(Stroke::new(
                                            if hovered_col { 1.5_f32 } else { 1.0_f32 },
                                            if hovered_col {
                                                p.primary
                                            } else {
                                                p.outline_variant
                                            },
                                        ))
                                        .inner_margin(Margin::symmetric(12, 24))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.vertical_centered(|ui| {
                                                ui.label(
                                                    RichText::new(if hovered_col {
                                                        "Drop here"
                                                    } else {
                                                        "No tasks"
                                                    })
                                                    .size(12.0)
                                                    .color(if hovered_col {
                                                        p.primary
                                                    } else {
                                                        p.muted
                                                    }),
                                                );
                                            });
                                        });
                                }

                                for &idx in col_indices {
                                    let task = &self.tasks[idx];
                                    let id = task.id;
                                    let is_overdue = is_task_overdue(task, now);
                                    let is_editing = self.editing_id == Some(id);
                                    let is_being_dragged = self.dragging_task_id == Some(id);

                                    let card_border = if is_editing {
                                        Stroke::new(1.6_f32, p.primary)
                                    } else if is_overdue {
                                        Stroke::new(1.2_f32, p.error)
                                    } else if is_being_dragged {
                                        Stroke::new(1.4_f32, p.primary)
                                    } else {
                                        Stroke::new(1.0_f32, p.outline_variant)
                                    };

                                    let card_fill = if is_being_dragged {
                                        p.surface_container
                                    } else {
                                        p.surface_container_lowest
                                    };

                                    let card_resp = Frame::NONE
                                        .fill(card_fill)
                                        .corner_radius(CornerRadius::same(14))
                                        .stroke(card_border)
                                        .shadow(
                                            if is_being_dragged || status == TaskStatus::Done {
                                                Shadow::NONE
                                            } else {
                                                p.card_shadow(false)
                                            },
                                        )
                                        .inner_margin(Margin::symmetric(13, 11))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());

                                            if is_editing {
                                                let mut checked_val = task.completed;
                                                let (save, cancel, toggled) =
                                                    render_edit_card_body(
                                                        ui,
                                                        id,
                                                        &mut checked_val,
                                                        &mut self.editing_text,
                                                        &mut self.editing_notes,
                                                        &mut self.editing_due,
                                                        &mut self.editing_status,
                                                        &mut self.editing_priority,
                                                        &mut self.editing_category,
                                                        &mut self.editing_recurrence,
                                                        self.editing_error.as_deref(),
                                                        p,
                                                    );
                                                if toggled {
                                                    edit_check_toggle = Some((id, checked_val));
                                                }
                                                if save {
                                                    commit_edit_req = true;
                                                }
                                                if cancel {
                                                    cancel_edit_req = true;
                                                }
                                            } else {
                                                // Top row: dedicated drag grip + title
                                                ui.horizontal_top(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 6.0;
                                                    let (grip_rect, grip_resp) =
                                                        ui.allocate_exact_size(
                                                            Vec2::new(12.0, 18.0),
                                                            Sense::drag(),
                                                        );
                                                    paint_grip_dots(
                                                        ui.painter(),
                                                        grip_rect,
                                                        if grip_resp.hovered() || is_being_dragged {
                                                            p.primary
                                                        } else {
                                                            p.outline
                                                        },
                                                    );
                                                    if grip_resp.drag_started() {
                                                        self.dragging_task_id = Some(id);
                                                    }
                                                    let grip_resp = grip_resp
                                                        .on_hover_cursor(if is_dragging {
                                                            CursorIcon::Grabbing
                                                        } else {
                                                            CursorIcon::Grab
                                                        })
                                                        .on_hover_text("Drag to move");
                                                    let _ = grip_resp;

                                                    let title_w = ui.available_width();
                                                    let title_rich = if status == TaskStatus::Done {
                                                        RichText::new(&task.text)
                                                            .size(13.2)
                                                            .strikethrough()
                                                            .color(p.muted)
                                                    } else {
                                                        RichText::new(&task.text)
                                                            .size(13.2)
                                                            .color(p.on_surface)
                                                    };
                                                    ui.allocate_ui(
                                                        Vec2::new(title_w, 0.0),
                                                        |ui| {
                                                            let title_resp = ui.add(
                                                                egui::Label::new(title_rich)
                                                                    .wrap()
                                                                    .sense(Sense::drag()),
                                                            );
                                                            if title_resp.drag_started() {
                                                                self.dragging_task_id = Some(id);
                                                            }
                                                            title_resp.on_hover_cursor(
                                                                if is_dragging {
                                                                    CursorIcon::Grabbing
                                                                } else {
                                                                    CursorIcon::Grab
                                                                },
                                                            );
                                                        },
                                                    );
                                                });

                                                if !task.notes.is_empty() {
                                                    ui.add_space(2.0);
                                                    ui.horizontal(|ui| {
                                                        ui.add_space(18.0);
                                                        ui.add(
                                                            egui::Label::new(
                                                                RichText::new(&task.notes)
                                                                    .size(11.3)
                                                                    .color(p.on_surface_variant),
                                                            )
                                                            .wrap(),
                                                        );
                                                    });
                                                }

                                                // Badges + Snooze row
                                                let has_badges = task.due_at.is_some()
                                                    || (status != TaskStatus::Done
                                                        && task.priority == Priority::High)
                                                    || task.category != Category::None
                                                    || task.recurrence != Recurrence::None;
                                                if has_badges {
                                                    ui.add_space(5.0);
                                                    ui.horizontal_wrapped(|ui| {
                                                        ui.spacing_mut().item_spacing =
                                                            Vec2::new(4.0, 4.0);
                                                        if let Some(ref due_str) = task.due_at {
                                                            let friendly =
                                                                format_friendly_due(due_str, now);
                                                            let (bg, fg, lbl) =
                                                                if status == TaskStatus::Done {
                                                                    (
                                                                        p.surface_container,
                                                                        p.muted,
                                                                        friendly,
                                                                    )
                                                                } else if is_overdue {
                                                                    (
                                                                        p.error_container,
                                                                        p.on_error_container,
                                                                        format!(
                                                                            "Overdue · {friendly}"
                                                                        ),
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
                                                        if status != TaskStatus::Done
                                                            && task.priority == Priority::High
                                                        {
                                                            pill_badge(
                                                                ui,
                                                                "High",
                                                                p.error_container,
                                                                p.on_error_container,
                                                            );
                                                        }
                                                        if task.category != Category::None {
                                                            let (c_bg, c_fg) =
                                                                p.category_colors(task.category);
                                                            pill_badge(
                                                                ui,
                                                                task.category.label(),
                                                                c_bg,
                                                                c_fg,
                                                            );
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
                                                                Stroke::new(
                                                                    1.0_f32,
                                                                    p.outline_variant,
                                                                ),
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
                                                                Stroke::new(
                                                                    1.0_f32,
                                                                    p.outline_variant,
                                                                ),
                                                            )
                                                            .on_hover_text("Snooze 1 hour")
                                                            .clicked()
                                                            {
                                                                snooze_req = Some((id, 60));
                                                            }
                                                        }
                                                    });
                                                }

                                                // Footer actions: Vector arrow move + Edit / Delete
                                                ui.add_space(6.0);
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 3.0;
                                                    if let Some(prev_s) = status.prev() {
                                                        if icon_button(
                                                            ui,
                                                            Icon::ArrowLeft,
                                                            24.0,
                                                            p.on_surface_variant,
                                                            p.surface_container,
                                                            card_fill,
                                                            &format!("Move to {}", prev_s.label()),
                                                        )
                                                        .clicked()
                                                        {
                                                            move_req =
                                                                Some((id, prev_s, None, false));
                                                        }
                                                    }
                                                    if let Some(next_s) = status.next() {
                                                        if icon_button(
                                                            ui,
                                                            Icon::ArrowRight,
                                                            24.0,
                                                            p.primary,
                                                            p.primary_container,
                                                            card_fill,
                                                            &format!("Move to {}", next_s.label()),
                                                        )
                                                        .clicked()
                                                        {
                                                            move_req =
                                                                Some((id, next_s, None, false));
                                                        }
                                                    }

                                                    ui.with_layout(
                                                        Layout::right_to_left(Align::Center),
                                                        |ui| {
                                                            ui.spacing_mut().item_spacing.x = 2.0;
                                                            if icon_button(
                                                                ui,
                                                                Icon::Trash,
                                                                24.0,
                                                                p.muted,
                                                                p.error_container,
                                                                card_fill,
                                                                "Delete",
                                                            )
                                                            .clicked()
                                                            {
                                                                delete_req = Some(id);
                                                            }
                                                            if icon_button(
                                                                ui,
                                                                Icon::Edit,
                                                                24.0,
                                                                p.muted,
                                                                p.surface_container,
                                                                card_fill,
                                                                "Edit",
                                                            )
                                                            .clicked()
                                                            {
                                                                edit_req = Some(id);
                                                            }
                                                        },
                                                    );
                                                });
                                            }
                                        });

                                    // Clipped left accent bar (never bleeds outside ScrollArea)
                                    if !is_editing
                                        && status != TaskStatus::Done
                                        && (is_overdue || task.priority == Priority::High)
                                    {
                                        let r = card_resp.response.rect;
                                        let bar = Rect::from_min_max(
                                            Pos2::new(r.left() + 1.0, r.top() + 10.0),
                                            Pos2::new(r.left() + 4.0, r.bottom() - 10.0),
                                        );
                                        ui.painter()
                                            .with_clip_rect(clip)
                                            .rect_filled(bar, CornerRadius::same(2), p.error);
                                    }

                                    // Determine exact drop insertion slot while dragging
                                    if hovered_col && chosen_before.is_none() {
                                        if let Some(pos) = pointer_pos {
                                            if pos.y < card_resp.response.rect.center().y {
                                                chosen_before = Some(id);
                                                indicator_y =
                                                    Some(card_resp.response.rect.top() - 3.5);
                                            }
                                        }
                                    }

                                    ui.add_space(7.0);
                                }

                                if hovered_col {
                                    drop_target = Some((status, chosen_before));
                                    if let Some(y) = indicator_y {
                                        let line = Rect::from_min_max(
                                            Pos2::new(ui.min_rect().left() + 4.0, y - 1.5),
                                            Pos2::new(ui.max_rect().right() - 4.0, y + 1.5),
                                        );
                                        ui.painter()
                                            .with_clip_rect(clip)
                                            .rect_filled(line, CornerRadius::same(2), p.primary);
                                    }
                                }
                            });
                    });

                col_rects[col_idx] = col_resp.response.rect;
                ui.data_mut(|d| d.insert_temp(prev_col_id, col_resp.response.rect));
            }
        });

        // Floating drag preview card
        if let Some(drag_id) = self.dragging_task_id {
            if let (Some(pos), Some(drag_task)) = (
                pointer_pos,
                self.tasks.iter().find(|t| t.id == drag_id),
            ) {
                egui::Area::new("kanban_drag_preview".into())
                    .interactable(false)
                    .fixed_pos(pos + Vec2::new(12.0, 10.0))
                    .order(egui::Order::Tooltip)
                    .show(ctx, |ui| {
                        Frame::NONE
                            .fill(p.surface_container_lowest)
                            .corner_radius(CornerRadius::same(12))
                            .stroke(Stroke::new(1.6_f32, p.primary))
                            .shadow(p.card_shadow(true))
                            .inner_margin(Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.set_max_width(220.0);
                                ui.label(semibold_text(&drag_task.text, 12.8, p.on_surface));
                            });
                    });
            }

            if pointer_released {
                if let Some((status, before_id)) = drop_target {
                    move_req = Some((drag_id, status, before_id, true));
                } else if let Some(pos) = pointer_pos {
                    for (col_idx, status) in TaskStatus::ALL.iter().copied().enumerate() {
                        if col_rects[col_idx].contains(pos) {
                            move_req = Some((drag_id, status, None, true));
                            break;
                        }
                    }
                }
                self.dragging_task_id = None;
            }
        }

        // Apply deferred actions cleanly
        if clear_done_req {
            self.clear_completed();
        }
        if let Some((status, text)) = quick_add_req {
            self.tasks.insert(
                0,
                Task {
                    id: next_id(),
                    text,
                    completed: status == TaskStatus::Done,
                    status: Some(status),
                    due_at: None,
                    notified: false,
                    priority: Priority::Medium,
                    category: self.category_filter.unwrap_or(Category::None),
                    recurrence: Recurrence::None,
                    notes: String::new(),
                },
            );
            self.kanban_quick_add_text.clear();
            self.kanban_quick_add_col = None;
            self.persist_tasks();
        }
        if let Some((id, mins)) = snooze_req {
            if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                t.due_at = Some(
                    (now + ChronoDuration::minutes(mins))
                        .format(DUE_FORMAT)
                        .to_string(),
                );
                t.notified = false;
                self.persist_tasks();
            }
        }
        if let Some((id, checked)) = edit_check_toggle {
            self.editing_status = if checked {
                TaskStatus::Done
            } else {
                TaskStatus::Todo
            };
            if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                t.set_status(self.editing_status);
                self.persist_tasks();
            }
        }
        if commit_edit_req {
            self.commit_active_edit(now);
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
        if let Some((id, status, before_id, silent)) = move_req {
            self.move_task(id, status, before_id, now, silent);
        }
    }
}

// ============================================================================
// List View
// ============================================================================

impl TodoApp {
    fn render_task_list(
        &mut self,
        ui: &mut egui::Ui,
        now: NaiveDateTime,
        total: usize,
        query: &str,
        p: &M3Palette,
    ) {
        let mut visible_indices: Vec<usize> = self
            .tasks
            .iter()
            .enumerate()
            .filter(|(_, t)| match self.filter {
                Filter::All => true,
                Filter::Active => !t.completed,
                Filter::Completed => t.completed,
            })
            .filter(|(_, t)| Self::matches_search_and_cat(t, self.category_filter, query))
            .map(|(i, _)| i)
            .collect();

        self.sorted_indices(&mut visible_indices);

        let mut toggle_req: Option<(u128, bool)> = None;
        let mut snooze_req: Option<(u128, i64)> = None;
        let mut edit_req: Option<u128> = None;
        let mut delete_req: Option<u128> = None;
        let mut commit_edit_req = false;
        let mut cancel_edit_req = false;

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
                        .inner_margin(Margin::symmetric(24, 36))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.vertical_centered(|ui| {
                                let (circle_rect, _) =
                                    ui.allocate_exact_size(Vec2::splat(52.0), Sense::hover());
                                let all_done = self.filter == Filter::Active
                                    && total > 0
                                    && query.is_empty();
                                ui.painter().circle_filled(
                                    circle_rect.center(),
                                    26.0,
                                    if all_done {
                                        p.success_container
                                    } else {
                                        p.primary_container
                                    },
                                );
                                paint_check_large(
                                    ui.painter(),
                                    circle_rect,
                                    if all_done {
                                        p.on_success_container
                                    } else {
                                        p.primary
                                    },
                                );
                                ui.add_space(12.0);
                                let (title, desc) = if !query.is_empty() {
                                    ("No matching tasks", "Try a different search keyword.")
                                } else {
                                    match self.filter {
                                        Filter::All => (
                                            "No tasks yet",
                                            "Type something above to add your first task.",
                                        ),
                                        Filter::Active => (
                                            "All caught up!",
                                            "You've completed every active task.",
                                        ),
                                        Filter::Completed => (
                                            "Nothing completed yet",
                                            "Check off a task to see it here.",
                                        ),
                                    }
                                };
                                ui.label(semibold_text(title, 15.5, p.on_surface));
                                ui.add_space(3.0);
                                ui.label(RichText::new(desc).size(13.0).color(p.muted));
                            });
                        });
                    return;
                }

                for idx in visible_indices {
                    let task = &self.tasks[idx];
                    let id = task.id;
                    let is_overdue = is_task_overdue(task, now);
                    let is_editing = self.editing_id == Some(id);

                    let card_id = ui.make_persistent_id(("task_card", id));
                    let prev_rect: Option<Rect> = ui.data(|d| d.get_temp(card_id));
                    let card_hovered =
                        prev_rect.is_some_and(|r| ui.rect_contains_pointer(r)) && !is_editing;

                    let card_fill = if task.completed && !is_editing {
                        p.surface_container_low
                    } else {
                        p.surface_container_lowest
                    };

                    let card_border = if is_editing {
                        Stroke::new(1.6_f32, p.primary)
                    } else if is_overdue {
                        Stroke::new(1.2_f32, p.error)
                    } else if card_hovered {
                        Stroke::new(1.1_f32, p.outline)
                    } else {
                        Stroke::new(1.0_f32, p.outline_variant)
                    };

                    let card_shadow = if task.completed && !card_hovered {
                        Shadow::NONE
                    } else {
                        p.card_shadow(card_hovered)
                    };

                    let frame_resp = Frame::NONE
                        .fill(card_fill)
                        .corner_radius(CornerRadius::same(16))
                        .stroke(card_border)
                        .shadow(card_shadow)
                        .inner_margin(Margin::symmetric(14, 12))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());

                            if is_editing {
                                let mut checked_val = task.completed;
                                let (save, cancel, toggled) = render_edit_card_body(
                                    ui,
                                    id,
                                    &mut checked_val,
                                    &mut self.editing_text,
                                    &mut self.editing_notes,
                                    &mut self.editing_due,
                                    &mut self.editing_status,
                                    &mut self.editing_priority,
                                    &mut self.editing_category,
                                    &mut self.editing_recurrence,
                                    self.editing_error.as_deref(),
                                    p,
                                );
                                if toggled {
                                    toggle_req = Some((id, checked_val));
                                }
                                if save {
                                    commit_edit_req = true;
                                }
                                if cancel {
                                    cancel_edit_req = true;
                                }
                            } else {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 10.0;

                                    let mut checked_val = task.completed;
                                    if m3_checkbox(ui, &mut checked_val, p).changed() {
                                        toggle_req = Some((id, checked_val));
                                    }

                                    let actions_w = 64.0_f32;
                                    let center_w =
                                        (ui.available_width() - actions_w - 10.0).max(80.0);

                                    ui.allocate_ui_with_layout(
                                        Vec2::new(center_w, 0.0),
                                        Layout::top_down(Align::LEFT),
                                        |ui| {
                                            ui.set_width(center_w);
                                            ui.spacing_mut().item_spacing.y = 4.0;

                                            let text_rich = if task.completed {
                                                RichText::new(&task.text)
                                                    .size(14.0)
                                                    .strikethrough()
                                                    .color(p.muted)
                                            } else {
                                                RichText::new(&task.text)
                                                    .size(14.0)
                                                    .color(p.on_surface)
                                            };
                                            ui.add(egui::Label::new(text_rich).wrap());

                                            if !task.notes.is_empty() {
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(&task.notes)
                                                            .size(12.0)
                                                            .color(p.on_surface_variant),
                                                    )
                                                    .wrap(),
                                                );
                                            }

                                            let in_prog =
                                                task.effective_status() == TaskStatus::InProgress;
                                            let show_badges = in_prog
                                                || task.due_at.is_some()
                                                || task.priority == Priority::High
                                                || task.category != Category::None
                                                || task.recurrence != Recurrence::None;

                                            if show_badges {
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.spacing_mut().item_spacing =
                                                        Vec2::new(5.0, 4.0);

                                                    if in_prog {
                                                        pill_badge(
                                                            ui,
                                                            "In Progress",
                                                            p.warning_container,
                                                            p.on_warning_container,
                                                        );
                                                    }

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

                                                    if task.category != Category::None {
                                                        let (c_bg, c_fg) =
                                                            p.category_colors(task.category);
                                                        pill_badge(
                                                            ui,
                                                            task.category.label(),
                                                            c_bg,
                                                            c_fg,
                                                        );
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

                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        if icon_button(
                                            ui,
                                            Icon::Edit,
                                            30.0,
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
                                            30.0,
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
                            }
                        });

                    ui.data_mut(|d| d.insert_temp(card_id, frame_resp.response.rect));

                    // Clipped left accent bar for Overdue or High priority active tasks
                    if !is_editing
                        && !task.completed
                        && (is_overdue || task.priority == Priority::High)
                    {
                        let r = frame_resp.response.rect;
                        let bar = Rect::from_min_max(
                            Pos2::new(r.left() + 1.0, r.top() + 12.0),
                            Pos2::new(r.left() + 4.5, r.bottom() - 12.0),
                        );
                        ui.painter()
                            .with_clip_rect(clip)
                            .rect_filled(bar, CornerRadius::same(2), p.error);
                    }

                    ui.add_space(8.0);
                }
            });

        // Apply deferred actions cleanly
        if let Some((id, checked)) = toggle_req {
            self.move_task(
                id,
                if checked {
                    TaskStatus::Done
                } else {
                    TaskStatus::Todo
                },
                None,
                now,
                false,
            );
        }
        if let Some((id, mins)) = snooze_req {
            if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
                t.due_at = Some(
                    (now + ChronoDuration::minutes(mins))
                        .format(DUE_FORMAT)
                        .to_string(),
                );
                t.notified = false;
                self.persist_tasks();
            }
        }
        if commit_edit_req {
            self.commit_active_edit(now);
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
    }

    fn commit_active_edit(&mut self, now: NaiveDateTime) {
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

        let mut spawned = None;
        let mut toast_msg = None;

        if let Some(task) = self.tasks.iter_mut().find(|t| t.id == id) {
            let trimmed = self.editing_text.trim();
            if !trimmed.is_empty() {
                task.text = trimmed.to_string();
            }
            if task.due_at != new_due {
                task.due_at = new_due;
                task.notified = false;
            }
            let old_status = task.effective_status();
            let new_status = self.editing_status;
            task.set_status(new_status);
            task.priority = self.editing_priority;
            task.category = self.editing_category;
            task.recurrence = self.editing_recurrence;
            task.notes = self.editing_notes.trim().to_string();

            if old_status != TaskStatus::Done && new_status == TaskStatus::Done {
                if let Some((next_task, msg)) = spawn_recurrence_if_needed(task, now) {
                    spawned = Some(next_task);
                    toast_msg = Some(msg);
                }
            }
        }

        if let Some(next_t) = spawned {
            self.tasks.insert(0, next_t);
        }
        self.persist_tasks();
        self.cancel_edit();
        if let Some(m) = toast_msg {
            self.show_toast(m, None);
        }
    }
}

// ============================================================================
// Shared Inline Edit Card (List & Kanban)
// ============================================================================

#[allow(clippy::too_many_arguments)]
fn render_edit_card_body(
    ui: &mut egui::Ui,
    task_id: u128,
    checked: &mut bool,
    editing_text: &mut String,
    editing_notes: &mut String,
    editing_due: &mut String,
    editing_status: &mut TaskStatus,
    editing_priority: &mut Priority,
    editing_category: &mut Category,
    editing_recurrence: &mut Recurrence,
    editing_error: Option<&str>,
    p: &M3Palette,
) -> (bool, bool, bool) {
    let mut save = false;
    let mut cancel = false;
    let mut toggled = false;

    ui.horizontal(|ui| {
        if m3_checkbox(ui, checked, p).changed() {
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

        egui::ComboBox::from_id_salt(("edit_status", task_id))
            .width(88.0)
            .selected_text(semibold_text(editing_status.label(), 11.0, p.on_surface))
            .show_ui(ui, |ui| {
                for st in TaskStatus::ALL {
                    ui.selectable_value(editing_status, st, st.label());
                }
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

        egui::ComboBox::from_id_salt(("edit_cat", task_id))
            .width(78.0)
            .selected_text(semibold_text(
                editing_category.label(),
                11.0,
                p.on_surface_variant,
            ))
            .show_ui(ui, |ui| {
                for cat in Category::ALL {
                    ui.selectable_value(editing_category, cat, cat.label());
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

    (save, cancel, toggled)
}

// ============================================================================
// Compact Visual Calendar & Time Picker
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

// ============================================================================
// Small Reusable Widgets
// ============================================================================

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

fn view_tab(ui: &mut egui::Ui, label: &str, selected: bool, p: &M3Palette) -> egui::Response {
    let (bg, fg, border) = if selected {
        (
            p.surface_container_lowest,
            p.on_surface,
            Stroke::new(0.8_f32, p.outline_variant),
        )
    } else {
        (Color32::TRANSPARENT, p.on_surface_variant, Stroke::NONE)
    };
    let btn = egui::Button::new(semibold_text(label, 12.0, fg))
        .fill(bg)
        .stroke(border)
        .corner_radius(CornerRadius::same(13))
        .min_size(Vec2::new(50.0, 26.0));
    ui.add(btn).on_hover_cursor(CursorIcon::PointingHand)
}

fn segmented_tab(
    ui: &mut egui::Ui,
    current: &mut Filter,
    value: Filter,
    label: &str,
    p: &M3Palette,
) {
    if view_tab(ui, label, *current == value, p).clicked() {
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

fn m3_checkbox(ui: &mut egui::Ui, checked: &mut bool, p: &M3Palette) -> egui::Response {
    let size = Vec2::splat(26.0);
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *checked = !*checked;
        response.mark_changed();
    }

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let center = rect.center();
        let radius = 10.0_f32;

        if response.hovered() {
            let halo = if *checked {
                p.primary_container
            } else {
                p.surface_container
            };
            painter.circle_filled(center, 14.5, halo);
        }

        if *checked {
            painter.circle_filled(center, radius, p.primary);
            let pts = [
                Pos2::new(center.x - 4.2, center.y + 0.3),
                Pos2::new(center.x - 1.1, center.y + 3.4),
                Pos2::new(center.x + 4.4, center.y - 3.0),
            ];
            painter.line_segment([pts[0], pts[1]], Stroke::new(2.1_f32, p.on_primary));
            painter.line_segment([pts[1], pts[2]], Stroke::new(2.1_f32, p.on_primary));
        } else {
            let stroke_color = if response.hovered() {
                p.primary
            } else {
                p.outline
            };
            painter.circle_stroke(center, radius, Stroke::new(1.8_f32, stroke_color));
        }
    }

    response.on_hover_cursor(CursorIcon::PointingHand)
}

// ============================================================================
// Background Worker (Tray Menu + Due Reminders Even While Hidden)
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
        let mut last_reminder_check = Instant::now() - Duration::from_secs(10);

        let restore_window = |shared: &Arc<Mutex<SharedState>>, ctx: &egui::Context| {
            if let Ok(s) = shared.lock() {
                win_util::show_and_focus(s.hwnd.load(Ordering::Relaxed));
            }
            ctx.request_repaint();
        };

        while !stop.load(Ordering::Relaxed) {
            // Wake-up signal from launching a second instance (shortcut / exe)
            if win_util::poll_wake_event(wake_event_raw) {
                restore_window(&shared, &ctx);
            }

            while let Ok(ev) = menu_rx.try_recv() {
                match ev.id.0.as_str() {
                    "open" => {
                        restore_window(&shared, &ctx);
                    }
                    "quit" => {
                        let hwnd = if let Ok(mut s) = shared.lock() {
                            s.quit_requested = true;
                            s.hwnd.load(Ordering::Relaxed)
                        } else {
                            0
                        };
                        win_util::request_close(hwnd);
                        ctx.request_repaint();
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

            if last_reminder_check.elapsed() >= Duration::from_secs(5) {
                last_reminder_check = Instant::now();
                let now = Local::now().naive_local();
                let mut due_notifications = Vec::new();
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
                    if dirty {
                        save_tasks_to_disk(&s.save_path, &s.tasks);
                        s.version += 1;
                        ctx.request_repaint();
                    }
                }
                for text in due_notifications {
                    send_notification("Task Due!", &text);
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
            status: Some(TaskStatus::Todo),
            due_at: next_due,
            notified: false,
            priority: task.priority,
            category: task.category,
            recurrence: task.recurrence,
            notes: task.notes.clone(),
        },
        msg,
    ))
}

/// Guaranteed strictly monotonic unique ID even within the same clock tick.
fn next_id() -> u128 {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let seq = SEQ.fetch_add(1, Ordering::Relaxed) as u128;
    (nanos & !0xFFFF) | (seq & 0xFFFF)
}

fn ensure_notification_identity() {
    let data_dir = get_data_dir();
    let _ = std::fs::create_dir_all(&data_dir);
    let icon_path = data_dir.join("tasks.ico");
    let needs_write = std::fs::metadata(&icon_path)
        .map(|m| m.len() != APP_ICON_ICO.len() as u64)
        .unwrap_or(true);
    if needs_write {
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
    let start_minimized_arg = std::env::args().any(|a| a == "--minimized");

    // Single-instance check: if already running, wake its window and exit cleanly.
    let Some(single_instance) = win_util::acquire_single_instance(!start_minimized_arg) else {
        return Ok(());
    };

    ensure_notification_identity();

    let settings = load_settings(&get_data_dir().join("settings.json"));
    let (rgba, width, height) = build_app_icon_rgba(settings.accent);
    let initial_size = if settings.kanban_view {
        [1080.0, 720.0]
    } else {
        [560.0, 740.0]
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(initial_size)
            .with_min_inner_size([440.0, 520.0])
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
