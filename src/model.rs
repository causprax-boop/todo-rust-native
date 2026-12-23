use chrono::{Datelike, Duration as ChronoDuration, Local, NaiveDate, NaiveDateTime, NaiveTime, Weekday};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

pub const APP_NAME: &str = "RustTodo";
pub const DUE_FORMAT: &str = "%Y-%m-%d %H:%M";

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub enum Priority {
    Low,
    #[default]
    Medium,
    High,
}

impl Priority {
    pub fn label(self) -> &'static str {
        match self {
            Priority::Low => "Low",
            Priority::Medium => "Med",
            Priority::High => "High",
        }
    }

    pub fn full_label(self) -> &'static str {
        match self {
            Priority::Low => "Low priority",
            Priority::Medium => "Medium priority",
            Priority::High => "High priority",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Recurrence {
    #[default]
    None,
    Daily,
    Weekdays,
    Weekly,
}

impl Recurrence {
    pub fn label(self) -> &'static str {
        match self {
            Recurrence::None => "No repeat",
            Recurrence::Daily => "Daily",
            Recurrence::Weekdays => "Weekdays",
            Recurrence::Weekly => "Weekly",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Recurrence::None => "",
            Recurrence::Daily => "Daily",
            Recurrence::Weekdays => "Weekdays",
            Recurrence::Weekly => "Weekly",
        }
    }

    pub fn next_due(self, current: Option<&str>) -> Option<String> {
        if self == Recurrence::None {
            return None;
        }
        let now = Local::now().naive_local();
        let base = current
            .and_then(|s| NaiveDateTime::parse_from_str(s, DUE_FORMAT).ok())
            .unwrap_or(now);

        let mut next = match self {
            Recurrence::None => return None,
            Recurrence::Daily => base + ChronoDuration::days(1),
            Recurrence::Weekdays => {
                let mut d = base + ChronoDuration::days(1);
                while matches!(d.weekday(), Weekday::Sat | Weekday::Sun) {
                    d += ChronoDuration::days(1);
                }
                d
            }
            Recurrence::Weekly => base + ChronoDuration::days(7),
        };

        // Ensure the next occurrence is strictly in the future if completing a very old overdue task
        while next <= now {
            next = match self {
                Recurrence::None => break,
                Recurrence::Daily => next + ChronoDuration::days(1),
                Recurrence::Weekdays => {
                    let mut d = next + ChronoDuration::days(1);
                    while matches!(d.weekday(), Weekday::Sat | Weekday::Sun) {
                        d += ChronoDuration::days(1);
                    }
                    d
                }
                Recurrence::Weekly => next + ChronoDuration::days(7),
            };
        }

        Some(next.format(DUE_FORMAT).to_string())
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Category {
    #[default]
    None,
    Work,
    Personal,
    Study,
    Errands,
}

impl Category {
    pub const ALL: [Category; 5] = [
        Category::None,
        Category::Work,
        Category::Personal,
        Category::Study,
        Category::Errands,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Category::None => "No tag",
            Category::Work => "Work",
            Category::Personal => "Personal",
            Category::Study => "Study",
            Category::Errands => "Errands",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum AccentColor {
    #[default]
    Blue,
    Violet,
    Teal,
    Green,
    Amber,
}

impl AccentColor {
    pub const ALL: [AccentColor; 5] = [
        AccentColor::Blue,
        AccentColor::Violet,
        AccentColor::Teal,
        AccentColor::Green,
        AccentColor::Amber,
    ];

    pub fn label(self) -> &'static str {
        match self {
            AccentColor::Blue => "Blue",
            AccentColor::Violet => "Violet",
            AccentColor::Teal => "Teal",
            AccentColor::Green => "Green",
            AccentColor::Amber => "Amber",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum TaskStatus {
    #[default]
    Todo,
    InProgress,
    Done,
}

impl TaskStatus {
    pub const ALL: [TaskStatus; 3] = [
        TaskStatus::Todo,
        TaskStatus::InProgress,
        TaskStatus::Done,
    ];

    pub fn label(self) -> &'static str {
        match self {
            TaskStatus::Todo => "To Do",
            TaskStatus::InProgress => "In Progress",
            TaskStatus::Done => "Done",
        }
    }

    pub fn prev(self) -> Option<TaskStatus> {
        match self {
            TaskStatus::Todo => None,
            TaskStatus::InProgress => Some(TaskStatus::Todo),
            TaskStatus::Done => Some(TaskStatus::InProgress),
        }
    }

    pub fn next(self) -> Option<TaskStatus> {
        match self {
            TaskStatus::Todo => Some(TaskStatus::InProgress),
            TaskStatus::InProgress => Some(TaskStatus::Done),
            TaskStatus::Done => None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Task {
    pub id: u128,
    pub text: String,
    pub completed: bool,
    #[serde(default)]
    pub status: Option<TaskStatus>,
    #[serde(default)]
    pub due_at: Option<String>,
    #[serde(default)]
    pub notified: bool,
    #[serde(default)]
    pub priority: Priority,
    #[serde(default)]
    pub category: Category,
    #[serde(default)]
    pub recurrence: Recurrence,
    #[serde(default)]
    pub notes: String,
}

impl Task {
    pub fn effective_status(&self) -> TaskStatus {
        match self.status {
            Some(s) => s,
            None => {
                if self.completed {
                    TaskStatus::Done
                } else {
                    TaskStatus::Todo
                }
            }
        }
    }

    pub fn set_status(&mut self, status: TaskStatus) {
        self.status = Some(status);
        self.completed = status == TaskStatus::Done;
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct UiSettings {
    pub dark_mode: bool,
    pub accent: AccentColor,
    pub close_to_tray: bool,
    pub start_minimized: bool,
    pub notifications_enabled: bool,
    pub kanban_view: bool,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            dark_mode: false,
            accent: AccentColor::Blue,
            close_to_tray: true,
            start_minimized: false,
            notifications_enabled: true,
            kanban_view: false,
        }
    }
}

#[derive(PartialEq, Clone, Copy, Debug)]
pub enum Filter {
    All,
    Active,
    Completed,
}

#[derive(PartialEq, Clone, Copy, Debug, Default)]
pub enum SortOrder {
    #[default]
    Manual,
    DueSoon,
    PriorityHigh,
    Newest,
}

impl SortOrder {
    pub fn label(self) -> &'static str {
        match self {
            SortOrder::Manual => "Manual",
            SortOrder::DueSoon => "Due soon",
            SortOrder::PriorityHigh => "Priority",
            SortOrder::Newest => "Newest",
        }
    }
}

pub fn parse_optional_due(raw: &str) -> Result<Option<String>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    NaiveDateTime::parse_from_str(trimmed, DUE_FORMAT)
        .map(|dt| Some(dt.format(DUE_FORMAT).to_string()))
        .map_err(|_| "Use format YYYY-MM-DD HH:MM (e.g. 2026-12-23 18:00)".to_string())
}

pub fn is_task_overdue(task: &Task, now: NaiveDateTime) -> bool {
    !task.completed
        && task.due_at.as_deref().is_some_and(|due_str| {
            NaiveDateTime::parse_from_str(due_str, DUE_FORMAT)
                .map(|dt| now >= dt)
                .unwrap_or(false)
        })
}

pub fn format_friendly_due(due_str: &str, now: NaiveDateTime) -> String {
    let Ok(dt) = NaiveDateTime::parse_from_str(due_str, DUE_FORMAT) else {
        return due_str.to_string();
    };
    let time_part = dt.format("%H:%M").to_string();
    if dt.date() == now.date() {
        format!("Today {time_part}")
    } else if dt.date() == now.date() + ChronoDuration::days(1) {
        format!("Tomorrow {time_part}")
    } else if dt.date() == now.date() - ChronoDuration::days(1) {
        format!("Yesterday {time_part}")
    } else {
        dt.format("%b %d · %H:%M").to_string()
    }
}

pub fn preset_today_18() -> String {
    let now = Local::now().naive_local();
    let target_time = NaiveTime::from_hms_opt(18, 0, 0).unwrap();
    let date = if now.time() >= target_time {
        now.date() + ChronoDuration::days(1)
    } else {
        now.date()
    };
    NaiveDateTime::new(date, target_time)
        .format(DUE_FORMAT)
        .to_string()
}

pub fn preset_tomorrow_9() -> String {
    let tomorrow = Local::now().naive_local().date() + ChronoDuration::days(1);
    let target_time = NaiveTime::from_hms_opt(9, 0, 0).unwrap();
    NaiveDateTime::new(tomorrow, target_time)
        .format(DUE_FORMAT)
        .to_string()
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    let (ny, nm) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    let first_next = NaiveDate::from_ymd_opt(ny, nm, 1).unwrap();
    (first_next - ChronoDuration::days(1)).day()
}

pub fn get_data_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(APP_NAME)
}

pub fn load_tasks(path: &PathBuf) -> Vec<Task> {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_tasks_to_disk(path: &PathBuf, tasks: &[Task]) {
    atomic_write_json(path, tasks);
}

pub fn load_settings(path: &PathBuf) -> UiSettings {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_settings_to_disk(path: &PathBuf, settings: &UiSettings) {
    atomic_write_json(path, settings);
}

/// Write JSON to a temp file first, then atomically rename into place so a crash
/// or power loss never leaves a truncated/corrupted tasks.json or settings.json.
fn atomic_write_json<T: Serialize + ?Sized>(path: &PathBuf, value: &T) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let Ok(json) = serde_json::to_string_pretty(value) else {
        return;
    };
    let tmp = path.with_extension("json.tmp");
    if fs::write(&tmp, json).is_ok() {
        if fs::rename(&tmp, path).is_err() {
            // Fallback on filesystems where rename over existing fails
            let _ = fs::remove_file(path);
            let _ = fs::rename(&tmp, path);
        }
    }
}

pub fn export_backup(tasks: &[Task]) -> Result<PathBuf, String> {
    let base_dir = dirs::document_dir()
        .or_else(dirs::download_dir)
        .unwrap_or_else(get_data_dir);
    let stamp = Local::now().format("%Y%m%d-%H%M%S").to_string();
    let dest = base_dir.join(format!("tasks-backup-{stamp}.json"));
    let json = serde_json::to_string_pretty(tasks).map_err(|e| e.to_string())?;
    fs::write(&dest, json).map_err(|e| e.to_string())?;
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_task_deserializes_with_status_sync() {
        let json = r#"{"id":1,"text":"Legacy","completed":true}"#;
        let t: Task = serde_json::from_str(json).unwrap();
        assert_eq!(t.effective_status(), TaskStatus::Done);
        assert_eq!(t.priority, Priority::Medium);
        assert_eq!(t.category, Category::None);
        assert_eq!(t.recurrence, Recurrence::None);

        let json_open = r#"{"id":2,"text":"Open","completed":false}"#;
        let t2: Task = serde_json::from_str(json_open).unwrap();
        assert_eq!(t2.effective_status(), TaskStatus::Todo);
    }

    #[test]
    fn set_status_keeps_completed_in_sync() {
        let mut t = Task {
            id: 1,
            text: "Test".into(),
            completed: false,
            status: None,
            due_at: None,
            notified: false,
            priority: Priority::Low,
            category: Category::Work,
            recurrence: Recurrence::None,
            notes: String::new(),
        };
        t.set_status(TaskStatus::InProgress);
        assert_eq!(t.effective_status(), TaskStatus::InProgress);
        assert!(!t.completed);
        t.set_status(TaskStatus::Done);
        assert!(t.completed);
        t.set_status(TaskStatus::Todo);
        assert!(!t.completed);
    }

    #[test]
    fn due_date_validation() {
        assert_eq!(parse_optional_due("  ").unwrap(), None);
        assert_eq!(
            parse_optional_due("2026-12-23 18:00").unwrap(),
            Some("2026-12-23 18:00".to_string())
        );
        assert!(parse_optional_due("23/12/2026").is_err());
        assert!(parse_optional_due("2026-13-45 99:99").is_err());
    }

    #[test]
    fn days_in_month_handles_leap_years() {
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2026, 2), 28);
        assert_eq!(days_in_month(2026, 12), 31);
        assert_eq!(days_in_month(2026, 4), 30);
    }

    #[test]
    fn recurrence_weekdays_skips_weekend() {
        let next = Recurrence::Weekdays.next_due(Some("2026-12-25 09:00")).unwrap();
        let dt = NaiveDateTime::parse_from_str(&next, DUE_FORMAT).unwrap();
        assert!(!matches!(dt.weekday(), Weekday::Sat | Weekday::Sun));
        assert!(dt > Local::now().naive_local());
    }
}
