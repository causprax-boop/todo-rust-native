use chrono::{Datelike, Duration as ChronoDuration, Local, NaiveDate, NaiveDateTime, NaiveTime, Weekday};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

pub const APP_NAME: &str = "RustTodo";
pub const DUE_FORMAT: &str = "%Y-%m-%d %H:%M";
pub const DATE_FORMAT: &str = "%Y-%m-%d";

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

        let step = |dt: NaiveDateTime| match self {
            Recurrence::None => dt,
            Recurrence::Daily => dt + ChronoDuration::days(1),
            Recurrence::Weekdays => {
                let mut d = dt + ChronoDuration::days(1);
                while matches!(d.weekday(), Weekday::Sat | Weekday::Sun) {
                    d += ChronoDuration::days(1);
                }
                d
            }
            Recurrence::Weekly => dt + ChronoDuration::days(7),
        };

        let mut next = step(base);
        while next <= now {
            next = step(next);
        }

        Some(next.format(DUE_FORMAT).to_string())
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

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct CustomTag {
    pub name: String,
    pub color_index: u8,
}

impl CustomTag {
    pub fn defaults() -> Vec<Self> {
        vec![
            Self { name: "Work".into(), color_index: 0 },
            Self { name: "Personal".into(), color_index: 1 },
            Self { name: "Study".into(), color_index: 2 },
            Self { name: "Errands".into(), color_index: 3 },
        ]
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct Subtask {
    pub id: u128,
    pub text: String,
    pub completed: bool,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Task {
    pub id: u128,
    pub text: String,
    pub completed: bool,
    #[serde(default)]
    pub due_at: Option<String>,
    #[serde(default)]
    pub notified: bool,
    #[serde(default)]
    pub priority: Priority,
    /// Tag name ("None" or "" means untagged; backward-compatible with old Category enum JSON strings!)
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub recurrence: Recurrence,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub subtasks: Vec<Subtask>,
}

impl Task {
    pub fn has_tag(&self) -> bool {
        let t = self.category.trim();
        !t.is_empty() && !t.eq_ignore_ascii_case("none")
    }

    pub fn subtask_counts(&self) -> (usize, usize) {
        let total = self.subtasks.len();
        let done = self.subtasks.iter().filter(|s| s.completed).count();
        (done, total)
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
    pub font_scale: f32,
    pub compact_mode: bool,
    pub mini_mode: bool,
    pub morning_digest_enabled: bool,
    pub morning_digest_hour: u32,
    pub last_digest_date: Option<String>,
    pub custom_tags: Vec<CustomTag>,
    pub streak_days: u32,
    pub last_completed_date: Option<String>,
    pub completed_history: Vec<String>,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            dark_mode: false,
            accent: AccentColor::Blue,
            close_to_tray: true,
            start_minimized: false,
            notifications_enabled: true,
            font_scale: 1.0,
            compact_mode: false,
            mini_mode: false,
            morning_digest_enabled: false,
            morning_digest_hour: 9,
            last_digest_date: None,
            custom_tags: CustomTag::defaults(),
            streak_days: 0,
            last_completed_date: None,
            completed_history: Vec::new(),
        }
    }
}

impl UiSettings {
    pub fn record_completion(&mut self, today: NaiveDate) {
        let today_str = today.format(DATE_FORMAT).to_string();
        self.completed_history.push(today_str.clone());
        // Keep last 400 completion records
        if self.completed_history.len() > 400 {
            let drain = self.completed_history.len() - 400;
            self.completed_history.drain(0..drain);
        }

        if self.last_completed_date.as_deref() == Some(&today_str) {
            return;
        }
        let yesterday = (today - ChronoDuration::days(1))
            .format(DATE_FORMAT)
            .to_string();
        if self.last_completed_date.as_deref() == Some(&yesterday) {
            self.streak_days = self.streak_days.saturating_add(1);
        } else {
            self.streak_days = 1;
        }
        self.last_completed_date = Some(today_str);
    }

    pub fn completed_this_week(&self, today: NaiveDate) -> usize {
        let cutoff = today - ChronoDuration::days(6);
        self.completed_history
            .iter()
            .filter_map(|s| NaiveDate::parse_from_str(s, DATE_FORMAT).ok())
            .filter(|&d| d >= cutoff && d <= today)
            .count()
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
            let _ = fs::remove_file(path);
            let _ = fs::rename(&tmp, path);
        }
    }
}

pub fn export_backup(tasks: &[Task]) -> Result<PathBuf, String> {
    let stamp = Local::now().format("%Y%m%d-%H%M%S").to_string();
    let filename = format!("tasks-backup-{stamp}.json");
    let json = serde_json::to_string_pretty(tasks).map_err(|e| e.to_string())?;

    let mut last_err = "No writable backup folder found".to_string();
    for dir in [dirs::document_dir(), dirs::download_dir(), Some(get_data_dir())]
        .into_iter()
        .flatten()
    {
        if let Err(e) = fs::create_dir_all(&dir) {
            last_err = e.to_string();
            continue;
        }
        let dest = dir.join(&filename);
        match fs::write(&dest, &json) {
            Ok(()) => return Ok(dest),
            Err(e) => last_err = e.to_string(),
        }
    }
    Err(last_err)
}

pub fn find_latest_backup() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    for dir in [dirs::document_dir(), dirs::download_dir(), Some(get_data_dir())]
        .into_iter()
        .flatten()
    {
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if name.starts_with("tasks-backup-") && name.ends_with(".json") {
                    if let Ok(meta) = entry.metadata() {
                        if let Ok(modified) = meta.modified() {
                            candidates.push((modified, p));
                        }
                    }
                }
            }
        }
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0));
    candidates.into_iter().next().map(|(_, p)| p)
}

pub fn import_backup_file(path: &PathBuf) -> Result<Vec<Task>, String> {
    let content = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let trimmed = content.trim_start_matches('\u{feff}');
    serde_json::from_str::<Vec<Task>>(trimmed).map_err(|e| format!("Invalid backup JSON: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_task_and_kanban_fields_deserialize_cleanly() {
        let json = r#"{"id":1,"text":"Legacy","completed":true,"status":"Done","category":"Work"}"#;
        let t: Task = serde_json::from_str(json).unwrap();
        assert!(t.completed);
        assert_eq!(t.priority, Priority::Medium);
        assert_eq!(t.category, "Work");
        assert!(t.has_tag());
        assert_eq!(t.recurrence, Recurrence::None);
        assert!(t.subtasks.is_empty());

        let untagged: Task = serde_json::from_str(r#"{"id":2,"text":"Plain","completed":false,"category":"None"}"#).unwrap();
        assert!(!untagged.has_tag());

        let settings_json = r#"{"dark_mode":true,"kanban_view":true}"#;
        let s: UiSettings = serde_json::from_str(settings_json).unwrap();
        assert!(s.dark_mode);
        assert!(s.close_to_tray);
        assert_eq!(s.custom_tags.len(), 4);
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

    #[test]
    fn streak_and_weekly_stats() {
        let mut s = UiSettings::default();
        let d1 = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
        let d2 = NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
        let d3 = NaiveDate::from_ymd_opt(2026, 12, 23).unwrap();
        s.record_completion(d1);
        s.record_completion(d2);
        s.record_completion(d2); // second task same day keeps streak=2
        s.record_completion(d3);
        assert_eq!(s.streak_days, 3);
        assert_eq!(s.completed_this_week(d3), 4);
    }
}
