// Hide the extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod icons;
mod model;
mod theme;

use auto_launch::{AutoLaunch, AutoLaunchBuilder};
use chrono::{Datelike, Duration as ChronoDuration, Local, NaiveDate, NaiveDateTime, NaiveTime};
use eframe::egui::{
    self, Align, Color32, CornerRadius, FontFamily, FontId, Frame, IconData, Layout, Margin, Pos2,
    Rect, RichText, Sense, Shadow, Stroke, Vec2, ViewportCommand,
};
use icons::{
    build_app_icon_rgba, icon_button, paint_brand_badge, paint_check_large, paint_clock_icon,
    paint_icon, Icon,
};
use model::{
    days_in_month, export_backup, format_friendly_due, get_data_dir, is_task_overdue,
    load_settings, load_tasks, parse_optional_due, preset_today_18, preset_tomorrow_9,
    save_settings_to_disk, save_tasks_to_disk, AccentColor, Category, Filter, Priority,
    Recurrence, SortOrder, Task, TaskStatus, UiSettings, APP_NAME, DUE_FORMAT,
};
use notify_rust::Notification;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use theme::{bold_text, install_modern_fonts, semibold_text, M3Palette};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

// ============================================================================
// Shared Background State (Reminders + System Tray)
// ============================================================================

struct SharedState {
    tasks: Vec<Task>,
    settings: UiSettings,
    save_path: PathBuf,
    quit_requested: bool,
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
            hour: now.hour().min(23),
            minute: (now.minute() / 5) * 5,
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

trait TimeHour {
    fn hour(&self) -> u32;
    fn minute(&self) -> u32;
}

impl TimeHour for NaiveDateTime {
    fn hour(&self) -> u32 {
        chrono::Timelike::hour(self)
    }
    fn minute(&self) -> u32 {
        chrono::Timelike::minute(self)
    }
}

// ============================================================================
// Main Application Struct
// ============================================================================

struct TodoApp {
    shared: Arc<Mutex<SharedState>>,
    settings_path: PathBuf,
    auto_launch_path: Option<String>,
    autostart_enabled: bool,

    // Keep tray icon alive for the lifetime of the app
    _tray_icon: Option<TrayIcon>,
    stop_bg: Arc<AtomicBool>,

    // Composer state
    new_task_text: String,
    new_due_text: String,
    new_priority: Priority,
    new_category: Category,
    new_recurrence: Recurrence,
    new_notes: String,
    show_composer_notes: bool,
    picker: DatePickerState,
    input_error: Option<String>,

    // View / Filter state
    filter: Filter,
    category_filter: Option<Category>,
    search_query: String,
    sort_order: SortOrder,

    // Inline editing state
    editing_id: Option<u128>,
    editing_text: String,
    editing_due: String,
    editing_priority: Priority,
    editing_category: Category,
    editing_recurrence: Recurrence,
    editing_notes: String,

    // UI overlays
    show_settings: bool,
    toast: Option<Toast>,
    pending_hide_on_start: bool,

    // Kanban state
    dragging_task_id: Option<u128>,
    kanban_quick_add_col: Option<TaskStatus>,
    kanban_quick_add_text: String,
}

impl TodoApp {
    fn new(cc: &eframe::CreationContext<'_>, start_minimized_arg: bool) -> Self {
        let data_dir = get_data_dir();
        let save_path = data_dir.join("tasks.json");
        let settings_path = data_dir.join("settings.json");

        let tasks = load_tasks(&save_path);
        let settings = load_settings(&settings_path);
        let auto_launch_path = std::env::current_exe()
            .ok()
            .map(|p| p.to_string_lossy().to_string());

        let autostart_enabled = build_auto_launcher(auto_launch_path.as_deref(), settings.start_minimized)
            .and_then(|a| a.is_enabled().ok())
            .unwrap_or(false);

        install_modern_fonts(&cc.egui_ctx);
        M3Palette::from_config(settings.dark_mode, settings.accent).apply(&cc.egui_ctx);

        // Send startup pending summary notification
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

        let shared = Arc::new(Mutex::new(SharedState {
            tasks,
            settings,
            save_path,
            quit_requested: false,
        }));

        // Background thread: handles due reminders AND tray events even while hidden
        let stop_bg = Arc::new(AtomicBool::new(false));
        spawn_background_worker(
            Arc::clone(&shared),
            Arc::clone(&stop_bg),
            cc.egui_ctx.clone(),
        );

        Self {
            shared,
            settings_path,
            auto_launch_path,
            autostart_enabled,
            _tray_icon: tray_icon,
            stop_bg,
            new_task_text: String::new(),
            new_due_text: String::new(),
            new_priority: Priority::Medium,
            new_category: Category::None,
            new_recurrence: Recurrence::None,
            new_notes: String::new(),
            show_composer_notes: false,
            picker: DatePickerState::from_now(),
            input_error: None,
            filter: Filter::All,
            category_filter: None,
            search_query: String::new(),
            sort_order: SortOrder::Manual,
            editing_id: None,
            editing_text: String::new(),
            editing_due: String::new(),
            editing_priority: Priority::Medium,
            editing_category: Category::None,
            editing_recurrence: Recurrence::None,
            editing_notes: String::new(),
            show_settings: false,
            toast: None,
            pending_hide_on_start,
            dragging_task_id: None,
            kanban_quick_add_col: None,
            kanban_quick_add_text: String::new(),
        }
    }

    fn settings(&self) -> UiSettings {
        self.shared.lock().unwrap().settings.clone()
    }

    fn update_settings(&self, ctx: &egui::Context, f: impl FnOnce(&mut UiSettings)) {
        let (new_settings, reapply) = {
            let mut state = self.shared.lock().unwrap();
            let prev_dark = state.settings.dark_mode;
            let prev_accent = state.settings.accent;
            f(&mut state.settings);
            save_settings_to_disk(&self.settings_path, &state.settings);
            (
                state.settings.clone(),
                prev_dark != state.settings.dark_mode || prev_accent != state.settings.accent,
            )
        };
        if reapply {
            M3Palette::from_config(new_settings.dark_mode, new_settings.accent).apply(ctx);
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

        let id = next_id();
        let task = Task {
            id,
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

        let notify = {
            let mut state = self.shared.lock().unwrap();
            state.tasks.insert(0, task);
            save_tasks_to_disk(&state.save_path, &state.tasks);
            state.settings.notifications_enabled
        };

        self.new_task_text.clear();
        self.new_due_text.clear();
        self.new_notes.clear();
        self.new_recurrence = Recurrence::None;
        self.show_composer_notes = false;
        self.picker.open = false;

        if notify {
            let body = match due_at {
                Some(due) => format!("{text} (due {due})"),
                None => text,
            };
            send_notification("Task added", &body);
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
        // Hide window on first frame if started with --minimized
        if self.pending_hide_on_start {
            self.pending_hide_on_start = false;
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        }

        // Handle close-to-tray gracefully
        if ctx.input(|i| i.viewport().close_requested()) {
            let (close_to_tray, quit_requested) = {
                let s = self.shared.lock().unwrap();
                (s.settings.close_to_tray, s.quit_requested)
            };
            if close_to_tray && !quit_requested && self._tray_icon.is_some() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            }
        }

        // Expire toast banners
        if let Some(ref toast) = self.toast {
            if Instant::now() >= toast.expires_at {
                self.toast = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        }

        let settings = self.settings();
        let p = M3Palette::from_config(settings.dark_mode, settings.accent);
        let now = Local::now().naive_local();

        let (total, completed, active, overdue_count) = {
            let state = self.shared.lock().unwrap();
            let total = state.tasks.len();
            let completed = state.tasks.iter().filter(|t| t.completed).count();
            let active = total - completed;
            let overdue = state
                .tasks
                .iter()
                .filter(|t| is_task_overdue(t, now))
                .count();
            (total, completed, active, overdue)
        };

        // Footer bar (plus Undo Delete toast when active!)
        egui::TopBottomPanel::bottom("footer")
            .frame(
                Frame::NONE
                    .fill(p.surface)
                    .inner_margin(Margin::symmetric(22, 10)),
            )
            .show_separator_line(false)
            .show(ctx, |ui| {
                if let Some(toast) = self.toast.clone() {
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
                                        let undo_fg =
                                            M3Palette::from_config(true, settings.accent).primary;
                                        let undo_btn = egui::Button::new(semibold_text(
                                            "Undo",
                                            12.5,
                                            undo_fg,
                                        ))
                                        .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 28))
                                        .stroke(Stroke::NONE)
                                        .corner_radius(CornerRadius::same(10));
                                        if ui.add(undo_btn).clicked() {
                                            let mut state = self.shared.lock().unwrap();
                                            let insert_at = idx.min(state.tasks.len());
                                            state.tasks.insert(insert_at, restored);
                                            save_tasks_to_disk(&state.save_path, &state.tasks);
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
                        format!("{overdue_count} overdue  ·  Close minimizes to tray")
                    } else if settings.close_to_tray && self._tray_icon.is_some() {
                        "Tray active  ·  Enter to add  ·  Esc to cancel".to_string()
                    } else {
                        "Saved automatically  ·  Enter to add".to_string()
                    };
                    let color = if overdue_count > 0 { p.error } else { p.muted };
                    ui.label(RichText::new(status).size(11.5).color(color));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(now.format("%a, %b %e").to_string())
                                .size(11.5)
                                .color(p.muted),
                        );
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(
                Frame::NONE.fill(p.surface).inner_margin(Margin {
                    left: 22,
                    right: 22,
                    top: 18,
                    bottom: 4,
                }),
            )
            .show(ctx, |ui| {
                // ------------------------------------------------------------
                // Header
                // ------------------------------------------------------------
                ui.horizontal(|ui| {
                    let (logo_rect, _) =
                        ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
                    paint_brand_badge(ui.painter(), logo_rect, p.primary, p.on_primary);

                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(bold_text("Tasks", 24.0, p.on_surface));
                        let subtitle = if total == 0 {
                            "Organize your day".to_string()
                        } else if active == 0 {
                            "All caught up — nice work!".to_string()
                        } else {
                            format!("{active} active  ·  {completed} of {total} done")
                        };
                        ui.label(
                            RichText::new(subtitle)
                                .size(12.5)
                                .color(p.on_surface_variant),
                        );
                    });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(
                            ui,
                            Icon::Settings,
                            34.0,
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
                            if settings.dark_mode {
                                Icon::Sun
                            } else {
                                Icon::Moon
                            },
                            34.0,
                            p.on_surface_variant,
                            p.surface_container,
                            p.surface,
                            if settings.dark_mode {
                                "Switch to Light mode"
                            } else {
                                "Switch to Dark mode"
                            },
                        )
                        .clicked()
                        {
                            self.update_settings(ctx, |s| s.dark_mode = !s.dark_mode);
                        }

                        ui.add_space(4.0);
                        // List | Board view toggle
                        Frame::NONE
                            .fill(p.surface_container_low)
                            .corner_radius(CornerRadius::same(16))
                            .inner_margin(Margin::same(3))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 2.0;
                                    let list_sel = !settings.kanban_view;
                                    let board_sel = settings.kanban_view;

                                    let board_btn = egui::Button::new(semibold_text(
                                        "Board",
                                        12.0,
                                        if board_sel {
                                            p.on_surface
                                        } else {
                                            p.on_surface_variant
                                        },
                                    ))
                                    .fill(if board_sel {
                                        p.surface_container_lowest
                                    } else {
                                        Color32::TRANSPARENT
                                    })
                                    .stroke(if board_sel {
                                        Stroke::new(0.8_f32, p.outline_variant)
                                    } else {
                                        Stroke::NONE
                                    })
                                    .corner_radius(CornerRadius::same(13))
                                    .min_size(Vec2::new(56.0, 26.0));
                                    if ui
                                        .add(board_btn)
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                        && !board_sel
                                    {
                                        self.update_settings(ctx, |s| s.kanban_view = true);
                                        let cur_w = ctx.screen_rect().width();
                                        if cur_w < 880.0 {
                                            ctx.send_viewport_cmd(ViewportCommand::InnerSize(
                                                Vec2::new(960.0, 740.0),
                                            ));
                                        }
                                    }

                                    let list_btn = egui::Button::new(semibold_text(
                                        "List",
                                        12.0,
                                        if list_sel {
                                            p.on_surface
                                        } else {
                                            p.on_surface_variant
                                        },
                                    ))
                                    .fill(if list_sel {
                                        p.surface_container_lowest
                                    } else {
                                        Color32::TRANSPARENT
                                    })
                                    .stroke(if list_sel {
                                        Stroke::new(0.8_f32, p.outline_variant)
                                    } else {
                                        Stroke::NONE
                                    })
                                    .corner_radius(CornerRadius::same(13))
                                    .min_size(Vec2::new(48.0, 26.0));
                                    if ui
                                        .add(list_btn)
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                        && !list_sel
                                    {
                                        self.update_settings(ctx, |s| s.kanban_view = false);
                                        let cur_w = ctx.screen_rect().width();
                                        if cur_w > 720.0 {
                                            ctx.send_viewport_cmd(ViewportCommand::InnerSize(
                                                Vec2::new(540.0, 720.0),
                                            ));
                                        }
                                    }
                                });
                            });
                    });
                });

                // Progress bar
                ui.add_space(10.0);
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
                    let fill_rect = Rect::from_min_size(
                        bar_rect.min,
                        Vec2::new(fill_w, bar_rect.height()),
                    );
                    ui.painter().rect_filled(
                        fill_rect,
                        CornerRadius::same(3),
                        if active == 0 { p.success } else { p.primary },
                    );
                }

                ui.add_space(14.0);

                // ------------------------------------------------------------
                // Settings Panel (Collapsible inline card)
                // ------------------------------------------------------------
                if self.show_settings {
                    self.render_settings_card(ui, ctx, &settings, &p);
                    ui.add_space(12.0);
                }

                // ------------------------------------------------------------
                // Elevated Composer Card
                // ------------------------------------------------------------
                self.render_composer_card(ui, now, &p);

                if let Some(ref err) = self.input_error {
                    ui.add_space(8.0);
                    Frame::NONE
                        .fill(p.error_container)
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(semibold_text(err, 12.0, p.on_error_container));
                        });
                }

                ui.add_space(14.0);

                // ------------------------------------------------------------
                // Search + Sort Row
                // ------------------------------------------------------------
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
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.search_query)
                                        .hint_text(RichText::new("Search tasks...").color(p.muted))
                                        .font(FontId::new(13.0, FontFamily::Proportional))
                                        .desired_width((ui.available_width() - clear_space).max(60.0))
                                        .frame(false),
                                );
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
                        .selected_text(semibold_text(self.sort_order.label(), 12.0, p.on_surface))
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

                ui.add_space(10.0);

                // ------------------------------------------------------------
                // Segmented Filter Bar + Category Pills + Clear Done (List view)
                // ------------------------------------------------------------
                if !settings.kanban_view {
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
                                if ui.add(clear_done).clicked() {
                                    let mut state = self.shared.lock().unwrap();
                                    let editing_removed = self.editing_id.is_some_and(|eid| {
                                        state.tasks.iter().any(|t| t.id == eid && t.completed)
                                    });
                                    state.tasks.retain(|t| !t.completed);
                                    save_tasks_to_disk(&state.save_path, &state.tasks);
                                    if editing_removed {
                                        self.editing_id = None;
                                        self.input_error = None;
                                    }
                                }
                            });
                        }
                    });
                }

                // Category filter chips (only shown when at least one task uses a category or filter active)
                let has_categorized = {
                    let s = self.shared.lock().unwrap();
                    s.tasks.iter().any(|t| t.category != Category::None)
                        || self.category_filter.is_some()
                };
                if has_categorized {
                    ui.add_space(8.0);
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

                ui.add_space(10.0);

                // ------------------------------------------------------------
                // Scrollable Task Card List OR Kanban Board
                // ------------------------------------------------------------
                if settings.kanban_view {
                    self.render_kanban_board(ui, ctx, now, &p);
                } else {
                    self.render_task_list(ui, now, total, &p);
                }
            });
    }
}

// ============================================================================
// UI Sections
// ============================================================================

impl TodoApp {
    fn render_settings_card(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        settings: &UiSettings,
        p: &M3Palette,
    ) {
        Frame::NONE
            .fill(p.surface_container_lowest)
            .corner_radius(CornerRadius::same(18))
            .stroke(Stroke::new(1.0_f32, p.outline_variant))
            .shadow(p.card_shadow(false))
            .inner_margin(Margin::symmetric(16, 14))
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
                // Accent color swatches
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Accent color").size(12.5).color(p.on_surface_variant));
                    ui.add_space(6.0);
                    for accent in AccentColor::ALL {
                        let color = M3Palette::accent_swatch(accent);
                        let selected = settings.accent == accent;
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
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(accent.label())
                            .clicked()
                        {
                            self.update_settings(ctx, |s| s.accent = accent);
                        }
                    }
                });

                ui.add_space(6.0);
                // Toggles
                ui.horizontal_wrapped(|ui| {
                    let mut startup = self.autostart_enabled;
                    if ui.checkbox(&mut startup, "Launch at startup").changed() {
                        self.sync_autostart(startup, settings.start_minimized);
                    }

                    let mut start_min = settings.start_minimized;
                    if ui
                        .checkbox(&mut start_min, "Start minimized to tray")
                        .changed()
                    {
                        self.update_settings(ctx, |s| s.start_minimized = start_min);
                        if self.autostart_enabled {
                            self.sync_autostart(true, start_min);
                        }
                    }

                    let mut close_tray = settings.close_to_tray;
                    if ui.checkbox(&mut close_tray, "Close to tray").changed() {
                        self.update_settings(ctx, |s| s.close_to_tray = close_tray);
                    }

                    let mut notif = settings.notifications_enabled;
                    if ui.checkbox(&mut notif, "Notifications").changed() {
                        self.update_settings(ctx, |s| s.notifications_enabled = notif);
                    }
                });

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if assist_chip(ui, "Export JSON backup", p).clicked() {
                        let tasks = self.shared.lock().unwrap().tasks.clone();
                        match export_backup(&tasks) {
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
                        RichText::new("v0.3.0  ·  Saved in Documents")
                            .size(11.5)
                            .color(p.muted),
                    );
                });
            });
    }

    fn render_composer_card(&mut self, ui: &mut egui::Ui, now: NaiveDateTime, p: &M3Palette) {
        Frame::NONE
            .fill(p.surface_container_lowest)
            .corner_radius(CornerRadius::same(20))
            .stroke(Stroke::new(1.0_f32, p.outline_variant))
            .shadow(p.card_shadow(false))
            .inner_margin(Margin::symmetric(16, 13))
            .show(ui, |ui| {
                let inner_w = ui.available_width();
                let btn_w = 80.0_f32;
                let input_w = (inner_w - btn_w - 10.0).max(120.0);

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let mut enter_pressed = false;
                    let mut task_edit_id = None;

                    Frame::NONE
                        .fill(p.surface_container_low)
                        .corner_radius(CornerRadius::same(14))
                        .inner_margin(Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.set_width((input_w - 24.0).max(80.0));
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut self.new_task_text)
                                    .hint_text(
                                        RichText::new("What needs to get done?").color(p.muted),
                                    )
                                    .font(FontId::new(14.5, FontFamily::Proportional))
                                    .desired_width(ui.available_width())
                                    .frame(false),
                            );
                            task_edit_id = Some(resp.id);
                            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                enter_pressed = true;
                            }
                        });

                    if primary_pill_button(ui, "+  Add", btn_w, 36.0, p).clicked() || enter_pressed
                    {
                        self.add_task();
                        if let Some(id) = task_edit_id {
                            ui.memory_mut(|m| m.request_focus(id));
                        }
                    }
                });

                // Optional notes input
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

                // Divider
                ui.add_space(9.0);
                let (div_rect, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                ui.painter()
                    .rect_filled(div_rect, CornerRadius::ZERO, p.divider);
                ui.add_space(7.0);

                // Row 2: Due date input + Calendar toggle + Quick presets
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
                    if due_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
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

                // Optional mini visual calendar + time picker
                if self.picker.open {
                    ui.add_space(8.0);
                    if let Some(chosen) = render_date_picker(ui, &mut self.picker, p) {
                        self.new_due_text = chosen;
                        self.input_error = None;
                        self.picker.open = false;
                    }
                }

                // Row 3: Priority + Category + Repeat + Note toggle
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

    fn render_kanban_board(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        now: NaiveDateTime,
        p: &M3Palette,
    ) {
        let mut tasks_snapshot = self.shared.lock().unwrap().tasks.clone();
        let query = self.search_query.trim().to_lowercase();

        let cat_filter = self.category_filter;
        let matches_filters = |t: &Task| -> bool {
            let cat_ok = match cat_filter {
                Some(cat) => t.category == cat,
                None => true,
            };
            let q_ok = query.is_empty()
                || t.text.to_lowercase().contains(&query)
                || t.notes.to_lowercase().contains(&query)
                || t.category.label().to_lowercase().contains(&query);
            cat_ok && q_ok
        };

        let gap = 12.0_f32;
        let total_w = ui.available_width();
        let total_h = ui.available_height().max(260.0);
        let col_w = ((total_w - gap * 2.0) / 3.0).max(160.0);

        let pointer_pos = ctx.pointer_interact_pos();
        let pointer_released = ctx.input(|i| i.pointer.any_released());

        let mut col_rects: [Rect; 3] = [Rect::NOTHING; 3];
        let mut changed = false;
        let mut move_action: Option<(u128, TaskStatus)> = None;
        let mut delete_id: Option<u128> = None;
        let mut quick_add_commit: Option<(TaskStatus, String)> = None;

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;

            for (col_idx, status) in TaskStatus::ALL.iter().copied().enumerate() {
                let mut col_indices: Vec<usize> = tasks_snapshot
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| t.effective_status() == status && matches_filters(t))
                    .map(|(i, _)| i)
                    .collect();

                match self.sort_order {
                    SortOrder::Manual => {}
                    SortOrder::DueSoon => {
                        col_indices.sort_by(|&a, &b| {
                            match (&tasks_snapshot[a].due_at, &tasks_snapshot[b].due_at) {
                                (Some(da), Some(db)) => da.cmp(db),
                                (Some(_), None) => std::cmp::Ordering::Less,
                                (None, Some(_)) => std::cmp::Ordering::Greater,
                                (None, None) => tasks_snapshot[b].id.cmp(&tasks_snapshot[a].id),
                            }
                        });
                    }
                    SortOrder::PriorityHigh => {
                        col_indices.sort_by(|&a, &b| {
                            tasks_snapshot[b]
                                .priority
                                .cmp(&tasks_snapshot[a].priority)
                                .then_with(|| tasks_snapshot[b].id.cmp(&tasks_snapshot[a].id))
                        });
                    }
                    SortOrder::Newest => {
                        col_indices
                            .sort_by(|&a, &b| tasks_snapshot[b].id.cmp(&tasks_snapshot[a].id));
                    }
                }

                let dot_color = match status {
                    TaskStatus::Todo => p.primary,
                    TaskStatus::InProgress => p.warning,
                    TaskStatus::Done => p.success,
                };

                // Highlight drop column when dragging over it
                let prev_col_id = ui.make_persistent_id(("kanban_col_rect", col_idx));
                let prev_rect: Option<Rect> = ui.data(|d| d.get_temp(prev_col_id));
                let is_drop_target = self.dragging_task_id.is_some()
                    && pointer_pos.is_some_and(|pos| prev_rect.is_some_and(|r| r.contains(pos)));

                let col_fill = if is_drop_target {
                    p.primary_container.linear_multiply(0.95)
                } else {
                    p.surface_container_low
                };
                let col_border = if is_drop_target {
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
                        ui.set_width((col_w - 20.0).max(140.0));
                        ui.set_min_height((total_h - 24.0).max(200.0));

                        // Column Header
                        ui.horizontal(|ui| {
                            let (dot_rect, _) =
                                ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                            ui.painter().circle_filled(dot_rect.center(), 4.5, dot_color);
                            ui.label(semibold_text(status.label(), 13.5, p.on_surface));
                            pill_badge(
                                ui,
                                &col_indices.len().to_string(),
                                p.surface_container_lowest,
                                p.on_surface_variant,
                            );

                            if status != TaskStatus::Done {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if tiny_chip(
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
                                        }
                                    }
                                });
                            }
                        });

                        // Quick-add input inside column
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
                                                RichText::new("New task title...").color(p.muted),
                                            )
                                            .font(FontId::new(12.5, FontFamily::Proportional))
                                            .desired_width(ui.available_width())
                                            .frame(false),
                                    );
                                    if !resp.has_focus()
                                        && self.kanban_quick_add_text.is_empty()
                                    {
                                        resp.request_focus();
                                    }
                                    if resp.lost_focus()
                                        && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                    {
                                        let trimmed = self.kanban_quick_add_text.trim().to_string();
                                        if !trimmed.is_empty() {
                                            quick_add_commit = Some((status, trimmed));
                                        }
                                    }
                                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                        self.kanban_quick_add_col = None;
                                        self.kanban_quick_add_text.clear();
                                    }
                                });
                        }

                        ui.add_space(8.0);

                        // Scrollable cards inside this column
                        egui::ScrollArea::vertical()
                            .id_salt(("kanban_scroll", col_idx))
                            .max_height((total_h - 80.0).max(160.0))
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                if col_indices.is_empty() {
                                    Frame::NONE
                                        .fill(Color32::TRANSPARENT)
                                        .corner_radius(CornerRadius::same(12))
                                        .stroke(Stroke::new(1.0_f32, p.outline_variant))
                                        .inner_margin(Margin::symmetric(12, 22))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.vertical_centered(|ui| {
                                                ui.label(
                                                    RichText::new(if is_drop_target {
                                                        "Drop here"
                                                    } else {
                                                        "No tasks"
                                                    })
                                                    .size(12.0)
                                                    .color(if is_drop_target {
                                                        p.primary
                                                    } else {
                                                        p.muted
                                                    }),
                                                );
                                            });
                                        });
                                }

                                for idx in col_indices {
                                    let task = &mut tasks_snapshot[idx];
                                    let id = task.id;
                                    let is_overdue = is_task_overdue(task, now);
                                    let is_editing = self.editing_id == Some(id);
                                    let is_being_dragged = self.dragging_task_id == Some(id);

                                    let card_border = if is_editing {
                                        Stroke::new(1.6_f32, p.primary)
                                    } else if is_overdue {
                                        Stroke::new(1.2_f32, p.error)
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
                                        .shadow(if is_being_dragged || status == TaskStatus::Done {
                                            Shadow::NONE
                                        } else {
                                            p.card_shadow(false)
                                        })
                                        .inner_margin(Margin::symmetric(11, 10))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());

                                            if is_editing {
                                                self.render_edit_card(ui, task, p, &mut changed);
                                            } else {
                                                // Title (draggable handle)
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
                                                let title_resp = ui.add(
                                                    egui::Label::new(title_rich)
                                                        .wrap()
                                                        .sense(Sense::drag()),
                                                );
                                                if title_resp.drag_started() {
                                                    self.dragging_task_id = Some(id);
                                                }

                                                if !task.notes.is_empty() {
                                                    ui.add_space(2.0);
                                                    ui.add(
                                                        egui::Label::new(
                                                            RichText::new(&task.notes)
                                                                .size(11.3)
                                                                .color(p.on_surface_variant),
                                                        )
                                                        .wrap(),
                                                    );
                                                }

                                                // Compact badges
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
                                                    });
                                                }

                                                // Footer action row: Move arrows + Edit / Delete
                                                ui.add_space(6.0);
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 4.0;
                                                    if let Some(prev_s) = status.prev() {
                                                        if tiny_chip(
                                                            ui,
                                                            "<-",
                                                            p.surface_container_low,
                                                            p.on_surface_variant,
                                                            Stroke::NONE,
                                                        )
                                                        .on_hover_text(format!(
                                                            "Move to {}",
                                                            prev_s.label()
                                                        ))
                                                        .clicked()
                                                        {
                                                            move_action = Some((id, prev_s));
                                                        }
                                                    }
                                                    if let Some(next_s) = status.next() {
                                                        if tiny_chip(
                                                            ui,
                                                            "->",
                                                            p.surface_container_low,
                                                            p.primary,
                                                            Stroke::NONE,
                                                        )
                                                        .on_hover_text(format!(
                                                            "Move to {}",
                                                            next_s.label()
                                                        ))
                                                        .clicked()
                                                        {
                                                            move_action = Some((id, next_s));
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
                                                                delete_id = Some(id);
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
                                                                self.editing_id = Some(id);
                                                                self.editing_text =
                                                                    task.text.clone();
                                                                self.editing_due = task
                                                                    .due_at
                                                                    .clone()
                                                                    .unwrap_or_default();
                                                                self.editing_priority =
                                                                    task.priority;
                                                                self.editing_category =
                                                                    task.category;
                                                                self.editing_recurrence =
                                                                    task.recurrence;
                                                                self.editing_notes =
                                                                    task.notes.clone();
                                                            }
                                                        },
                                                    );
                                                });
                                            }
                                        });

                                    // Also allow dragging from card background
                                    let bg_drag = ui.interact(
                                        card_resp.response.rect,
                                        ui.make_persistent_id(("kanban_drag", id)),
                                        Sense::drag(),
                                    );
                                    if bg_drag.drag_started() {
                                        self.dragging_task_id = Some(id);
                                    }

                                    // Left accent bar for overdue / high priority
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
                                            .rect_filled(bar, CornerRadius::same(2), p.error);
                                    }

                                    ui.add_space(7.0);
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
                tasks_snapshot.iter().find(|t| t.id == drag_id),
            ) {
                egui::Area::new("kanban_drag_preview".into())
                    .interactable(false)
                    .fixed_pos(pos + Vec2::new(10.0, 10.0))
                    .order(egui::Order::Tooltip)
                    .show(ctx, |ui| {
                        Frame::NONE
                            .fill(p.surface_container_lowest)
                            .corner_radius(CornerRadius::same(12))
                            .stroke(Stroke::new(1.5_f32, p.primary))
                            .shadow(p.card_shadow(true))
                            .inner_margin(Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.set_max_width(200.0);
                                ui.label(semibold_text(&drag_task.text, 12.8, p.on_surface));
                            });
                    });
            }

            if pointer_released {
                if let Some(pos) = pointer_pos {
                    for (col_idx, status) in TaskStatus::ALL.iter().copied().enumerate() {
                        if col_rects[col_idx].contains(pos) {
                            move_action = Some((drag_id, status));
                            break;
                        }
                    }
                }
                self.dragging_task_id = None;
            }
        }

        // Apply quick-add in column
        if let Some((status, text)) = quick_add_commit {
            tasks_snapshot.insert(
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
            changed = true;
        }

        // Apply column move (drag-drop OR arrow click)
        if let Some((id, new_status)) = move_action {
            let mut spawned: Option<Task> = None;
            let mut msg: Option<String> = None;
            if let Some(task) = tasks_snapshot.iter_mut().find(|t| t.id == id) {
                let old_status = task.effective_status();
                if old_status != new_status {
                    task.set_status(new_status);
                    changed = true;
                    if old_status != TaskStatus::Done
                        && new_status == TaskStatus::Done
                        && task.recurrence != Recurrence::None
                    {
                        let next_due = task.recurrence.next_due(task.due_at.as_deref());
                        spawned = Some(Task {
                            id: next_id(),
                            text: task.text.clone(),
                            completed: false,
                            status: Some(TaskStatus::Todo),
                            due_at: next_due.clone(),
                            notified: false,
                            priority: task.priority,
                            category: task.category,
                            recurrence: task.recurrence,
                            notes: task.notes.clone(),
                        });
                        msg = Some(match next_due {
                            Some(d) => format!(
                                "Done! Next {} scheduled for {}",
                                task.recurrence.short_label(),
                                format_friendly_due(&d, now)
                            ),
                            None => "Moved to Done · Next repeat added".to_string(),
                        });
                    } else {
                        msg = Some(format!("Moved to {}", new_status.label()));
                    }
                }
            }
            if let Some(t) = spawned {
                tasks_snapshot.insert(0, t);
            }
            if let Some(m) = msg {
                self.show_toast(m, None);
            }
        }

        // Apply delete
        if let Some(id) = delete_id {
            if let Some(pos) = tasks_snapshot.iter().position(|t| t.id == id) {
                let removed = tasks_snapshot.remove(pos);
                self.show_toast("Task deleted", Some((pos, removed)));
                if self.editing_id == Some(id) {
                    self.editing_id = None;
                    self.input_error = None;
                }
                changed = true;
            }
        }

        if changed {
            let mut state = self.shared.lock().unwrap();
            state.tasks = tasks_snapshot;
            save_tasks_to_disk(&state.save_path, &state.tasks);
        }
    }

    fn render_task_list(
        &mut self,
        ui: &mut egui::Ui,
        now: NaiveDateTime,
        total: usize,
        p: &M3Palette,
    ) {
        let mut tasks_snapshot = self.shared.lock().unwrap().tasks.clone();
        let query = self.search_query.trim().to_lowercase();

        // Filter indices
        let mut visible_indices: Vec<usize> = tasks_snapshot
            .iter()
            .enumerate()
            .filter(|(_, t)| match self.filter {
                Filter::All => true,
                Filter::Active => !t.completed,
                Filter::Completed => t.completed,
            })
            .filter(|(_, t)| match self.category_filter {
                Some(cat) => t.category == cat,
                None => true,
            })
            .filter(|(_, t)| {
                if query.is_empty() {
                    true
                } else {
                    t.text.to_lowercase().contains(&query)
                        || t.notes.to_lowercase().contains(&query)
                        || t.category.label().to_lowercase().contains(&query)
                }
            })
            .map(|(i, _)| i)
            .collect();

        // Sort visible indices
        match self.sort_order {
            SortOrder::Manual => {}
            SortOrder::DueSoon => {
                visible_indices.sort_by(|&a, &b| {
                    let ta = &tasks_snapshot[a];
                    let tb = &tasks_snapshot[b];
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
                visible_indices.sort_by(|&a, &b| {
                    let ta = &tasks_snapshot[a];
                    let tb = &tasks_snapshot[b];
                    ta.completed
                        .cmp(&tb.completed)
                        .then_with(|| tb.priority.cmp(&ta.priority))
                        .then_with(|| tb.id.cmp(&ta.id))
                });
            }
            SortOrder::Newest => {
                visible_indices.sort_by(|&a, &b| tasks_snapshot[b].id.cmp(&tasks_snapshot[a].id));
            }
        }

        let mut changed = false;
        let mut delete_id: Option<u128> = None;
        let mut spawn_recurring: Vec<Task> = Vec::new();
        let mut toast_msg: Option<String> = None;

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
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
                                    && self.search_query.is_empty();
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
                                let (title, desc) = if !self.search_query.is_empty() {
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
                    let task = &mut tasks_snapshot[idx];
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
                                self.render_edit_card(ui, task, p, &mut changed);
                            } else {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 10.0;

                                    let was_completed = task.completed;
                                    if m3_checkbox(ui, &mut task.completed, p).changed() {
                                        task.set_status(if task.completed {
                                            TaskStatus::Done
                                        } else {
                                            TaskStatus::Todo
                                        });
                                        changed = true;
                                        // Recurring rollover: spawn next scheduled occurrence!
                                        if !was_completed
                                            && task.completed
                                            && task.recurrence != Recurrence::None
                                        {
                                            let next_due =
                                                task.recurrence.next_due(task.due_at.as_deref());
                                            spawn_recurring.push(Task {
                                                id: next_id(),
                                                text: task.text.clone(),
                                                completed: false,
                                                status: Some(TaskStatus::Todo),
                                                due_at: next_due.clone(),
                                                notified: false,
                                                priority: task.priority,
                                                category: task.category,
                                                recurrence: task.recurrence,
                                                notes: task.notes.clone(),
                                            });
                                            toast_msg = Some(match next_due {
                                                Some(d) => format!(
                                                    "Next {} task scheduled for {}",
                                                    task.recurrence.short_label(),
                                                    format_friendly_due(&d, now)
                                                ),
                                                None => "Next recurring task added".to_string(),
                                            });
                                        }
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

                                            // Badges row (status, due, priority, category, repeat, snooze)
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

                                                    // One-click Snooze on overdue tasks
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
                                                            task.due_at = Some(
                                                                (now + ChronoDuration::minutes(15))
                                                                    .format(DUE_FORMAT)
                                                                    .to_string(),
                                                            );
                                                            task.notified = false;
                                                            changed = true;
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
                                                            task.due_at = Some(
                                                                (now + ChronoDuration::hours(1))
                                                                    .format(DUE_FORMAT)
                                                                    .to_string(),
                                                            );
                                                            task.notified = false;
                                                            changed = true;
                                                        }
                                                    }
                                                });
                                            }
                                        },
                                    );

                                    // Right action icons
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
                                            self.editing_id = Some(id);
                                            self.editing_text = task.text.clone();
                                            self.editing_due =
                                                task.due_at.clone().unwrap_or_default();
                                            self.editing_priority = task.priority;
                                            self.editing_category = task.category;
                                            self.editing_recurrence = task.recurrence;
                                            self.editing_notes = task.notes.clone();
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
                                            delete_id = Some(id);
                                        }
                                    });
                                });
                            }
                        });

                    ui.data_mut(|d| d.insert_temp(card_id, frame_resp.response.rect));

                    // Left accent bar for Overdue or High priority active tasks
                    if !is_editing && !task.completed {
                        let accent_color = if is_overdue {
                            Some(p.error)
                        } else if task.priority == Priority::High {
                            Some(p.error)
                        } else if task.priority == Priority::Medium {
                            None
                        } else {
                            None
                        };
                        if let Some(bar_col) = accent_color {
                            let r = frame_resp.response.rect;
                            let bar = Rect::from_min_max(
                                Pos2::new(r.left() + 1.0, r.top() + 12.0),
                                Pos2::new(r.left() + 4.5, r.bottom() - 12.0),
                            );
                            ui.painter().rect_filled(bar, CornerRadius::same(2), bar_col);
                        }
                    }

                    ui.add_space(8.0);
                }
            });

        // Commit mutations cleanly
        if !spawn_recurring.is_empty() {
            for t in spawn_recurring {
                tasks_snapshot.insert(0, t);
            }
            changed = true;
        }

        if let Some(id) = delete_id {
            if let Some(pos) = tasks_snapshot.iter().position(|t| t.id == id) {
                let removed = tasks_snapshot.remove(pos);
                self.show_toast("Task deleted", Some((pos, removed)));
                if self.editing_id == Some(id) {
                    self.editing_id = None;
                    self.input_error = None;
                }
                changed = true;
            }
        }

        if let Some(msg) = toast_msg {
            self.show_toast(msg, None);
        }

        if changed {
            let mut state = self.shared.lock().unwrap();
            state.tasks = tasks_snapshot;
            save_tasks_to_disk(&state.save_path, &state.tasks);
        }
    }

    fn render_edit_card(
        &mut self,
        ui: &mut egui::Ui,
        task: &mut Task,
        p: &M3Palette,
        changed: &mut bool,
    ) {
        ui.horizontal(|ui| {
            if m3_checkbox(ui, &mut task.completed, p).changed() {
                task.set_status(if task.completed {
                    TaskStatus::Done
                } else {
                    TaskStatus::Todo
                });
                *changed = true;
            }
            ui.add_space(6.0);
            let edit_w = (ui.available_width() - 24.0).max(80.0);
            Frame::NONE
                .fill(p.surface_container_low)
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.set_width(edit_w);
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.editing_text)
                            .font(FontId::new(14.0, FontFamily::Proportional))
                            .desired_width(ui.available_width())
                            .frame(false),
                    );
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        self.commit_edit(task, changed);
                    }
                });
        });

        ui.add_space(6.0);
        Frame::NONE
            .fill(p.surface_container_low)
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(10, 5))
            .show(ui, |ui| {
                ui.set_width((ui.available_width() - 20.0).max(80.0));
                ui.add(
                    egui::TextEdit::singleline(&mut self.editing_notes)
                        .hint_text(RichText::new("Notes (optional)...").color(p.muted))
                        .font(FontId::new(12.0, FontFamily::Proportional))
                        .desired_width(ui.available_width())
                        .frame(false),
                );
            });

        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            Frame::NONE
                .fill(p.surface_container_low)
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.editing_due)
                            .hint_text(RichText::new("YYYY-MM-DD HH:MM").color(p.muted))
                            .font(FontId::monospace(11.5))
                            .desired_width(142.0)
                            .frame(false),
                    );
                });

            egui::ComboBox::from_id_salt(("edit_prio", task.id))
                .width(76.0)
                .selected_text(semibold_text(
                    self.editing_priority.label(),
                    11.5,
                    p.priority_color(self.editing_priority),
                ))
                .show_ui(ui, |ui| {
                    for pr in [Priority::High, Priority::Medium, Priority::Low] {
                        ui.selectable_value(&mut self.editing_priority, pr, pr.full_label());
                    }
                });

            egui::ComboBox::from_id_salt(("edit_cat", task.id))
                .width(86.0)
                .selected_text(semibold_text(
                    self.editing_category.label(),
                    11.5,
                    p.on_surface_variant,
                ))
                .show_ui(ui, |ui| {
                    for cat in Category::ALL {
                        ui.selectable_value(&mut self.editing_category, cat, cat.label());
                    }
                });

            egui::ComboBox::from_id_salt(("edit_rec", task.id))
                .width(88.0)
                .selected_text(semibold_text(
                    self.editing_recurrence.label(),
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
                        ui.selectable_value(&mut self.editing_recurrence, rec, rec.label());
                    }
                });
        });

        ui.add_space(6.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if primary_pill_button(ui, "Save", 64.0, 28.0, p).clicked() {
                self.commit_edit(task, changed);
            }
            let cancel_btn = egui::Button::new(semibold_text(
                "Cancel",
                12.0,
                p.on_surface_variant,
            ))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(14))
            .min_size(Vec2::new(56.0, 28.0));
            if ui.add(cancel_btn).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.input_error = None;
                self.editing_id = None;
            }
        });
    }

    fn commit_edit(&mut self, task: &mut Task, changed: &mut bool) {
        let trimmed = self.editing_text.trim();
        match parse_optional_due(&self.editing_due) {
            Ok(new_due) => {
                if !trimmed.is_empty() {
                    task.text = trimmed.to_string();
                }
                if task.due_at != new_due {
                    task.due_at = new_due;
                    task.notified = false;
                }
                task.priority = self.editing_priority;
                task.category = self.editing_category;
                task.recurrence = self.editing_recurrence;
                task.notes = self.editing_notes.trim().to_string();
                self.input_error = None;
                self.editing_id = None;
                *changed = true;
            }
            Err(msg) => {
                self.input_error = Some(msg);
            }
        }
    }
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
            // Month navigation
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
                        for _col in 0..7 {
                            if cell < offset || cell >= offset + total_days {
                                ui.label("");
                            } else {
                                let day = (cell - offset + 1) as u32;
                                let is_sel = picker.selected_day == day;
                                let is_today = today.year() == picker.year
                                    && today.month() == picker.month
                                    && today.day() == day;
                                let (bg, fg, border) = if is_sel {
                                    (p.primary, p.on_primary, Stroke::NONE)
                                } else if is_today {
                                    (
                                        p.primary_container,
                                        p.on_primary_container,
                                        Stroke::NONE,
                                    )
                                } else {
                                    (Color32::TRANSPARENT, p.on_surface, Stroke::NONE)
                                };
                                let btn = egui::Button::new(semibold_text(
                                    &day.to_string(),
                                    11.0,
                                    fg,
                                ))
                                .fill(bg)
                                .stroke(border)
                                .corner_radius(CornerRadius::same(8))
                                .min_size(Vec2::new(28.0, 22.0));
                                if ui.add(btn).clicked() {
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
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn segmented_tab(
    ui: &mut egui::Ui,
    current: &mut Filter,
    value: Filter,
    label: &str,
    p: &M3Palette,
) {
    let selected = *current == value;
    let (bg, fg) = if selected {
        (p.surface_container_lowest, p.on_surface)
    } else {
        (Color32::TRANSPARENT, p.on_surface_variant)
    };
    let mut btn = egui::Button::new(semibold_text(label, 12.0, fg))
        .fill(bg)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(13))
        .min_size(Vec2::new(0.0, 26.0));
    if selected {
        btn = btn.stroke(Stroke::new(0.8_f32, p.outline_variant));
    }
    if ui
        .add(btn)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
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
    ui.add(btn).on_hover_cursor(egui::CursorIcon::PointingHand)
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

    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

// ============================================================================
// Background Worker (Tray Menu + Due Reminders Even While Hidden)
// ============================================================================

fn spawn_background_worker(
    shared: Arc<Mutex<SharedState>>,
    stop: Arc<AtomicBool>,
    ctx: egui::Context,
) {
    thread::spawn(move || {
        let menu_rx = MenuEvent::receiver();
        let tray_rx = TrayIconEvent::receiver();
        let mut last_reminder_check = Instant::now() - Duration::from_secs(10);

        while !stop.load(Ordering::Relaxed) {
            // Drain tray menu events
            while let Ok(ev) = menu_rx.try_recv() {
                match ev.id.0.as_str() {
                    "open" => {
                        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                        ctx.send_viewport_cmd(ViewportCommand::Focus);
                        ctx.request_repaint();
                    }
                    "quit" => {
                        if let Ok(mut s) = shared.lock() {
                            s.quit_requested = true;
                        }
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                        ctx.request_repaint();
                    }
                    _ => {}
                }
            }

            // Drain tray icon left-click events
            while let Ok(ev) = tray_rx.try_recv() {
                if matches!(
                    ev,
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    }
                ) {
                    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                    ctx.request_repaint();
                }
            }

            // Check due-time reminders every 5 seconds
            if last_reminder_check.elapsed() >= Duration::from_secs(5) {
                last_reminder_check = Instant::now();
                let now = Local::now().naive_local();
                let mut due_notifications = Vec::new();
                if let Ok(mut s) = shared.lock() {
                    let mut dirty = false;
                    let enabled = s.settings.notifications_enabled;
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

fn next_id() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
}

fn send_notification(title: &str, body: &str) {
    let _ = Notification::new().summary(title).body(body).show();
}

fn main() -> eframe::Result<()> {
    let start_minimized_arg = std::env::args().any(|a| a == "--minimized");
    let settings = load_settings(&get_data_dir().join("settings.json"));
    let (rgba, width, height) = build_app_icon_rgba(settings.accent);

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([540.0, 720.0])
            .with_min_inner_size([440.0, 520.0])
            .with_title("Tasks")
            .with_icon(Arc::new(IconData {
                rgba,
                width,
                height,
            })),
        ..Default::default()
    };

    eframe::run_native(
        "Tasks",
        options,
        Box::new(move |cc| Ok(Box::new(TodoApp::new(cc, start_minimized_arg)))),
    )
}
