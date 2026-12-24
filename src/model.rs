use chrono::{Datelike, Duration as ChronoDuration, Local, NaiveDate, NaiveDateTime, NaiveTime, Weekday};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub const APP_NAME: &str = "RustTodo";
pub const DUE_FORMAT: &str = "%Y-%m-%d %H:%M";
pub const DATE_FORMAT: &str = "%Y-%m-%d";
pub const DEFAULT_SYNC_PORT: u16 = 48765;
pub const TOMBSTONE_TTL_MS: i64 = 30 * 24 * 60 * 60 * 1000;

pub fn now_epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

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

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct TaskImage {
    pub id: u128,
    pub name: String,
    /// Filename stored inside `%LOCALAPPDATA%\RustTodo\attachments\`
    pub file: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct TaskLink {
    pub id: u128,
    pub url: String,
    #[serde(default)]
    pub title: String,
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
    #[serde(default)]
    pub images: Vec<TaskImage>,
    #[serde(default)]
    pub links: Vec<TaskLink>,
    #[serde(default)]
    pub updated_at: i64,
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

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SyncMethod {
    #[default]
    None,
    LocalWifi,
    SharedFolder,
    GitHubGist,
    /// Legacy alias kept only so old settings.json deserializes safely as None.
    #[serde(other)]
    Other,
}

impl SyncMethod {
    pub const ALL: [SyncMethod; 4] = [
        SyncMethod::None,
        SyncMethod::LocalWifi,
        SyncMethod::SharedFolder,
        SyncMethod::GitHubGist,
    ];

    pub fn effective(self) -> Self {
        if self == SyncMethod::Other {
            SyncMethod::None
        } else {
            self
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SyncMethod::None | SyncMethod::Other => "Off",
            SyncMethod::LocalWifi => "Wi-Fi",
            SyncMethod::SharedFolder => "Folder",
            SyncMethod::GitHubGist => "GitHub",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
pub struct DeletedTask {
    pub id: u128,
    pub deleted_at: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct SyncConfig {
    pub method: SyncMethod,
    pub auto_sync: bool,
    pub wifi_server_enabled: bool,
    pub wifi_port: u16,
    pub wifi_pin: String,
    pub shared_folder: String,
    pub github_token: String,
    pub github_gist_id: String,
    pub deleted_tombstones: Vec<DeletedTask>,
    pub last_sync_at: Option<String>,
}

pub fn generate_wifi_pin() -> String {
    let mut bytes = [0u8; 8];
    #[cfg(windows)]
    let ok = {
        #[link(name = "advapi32")]
        extern "system" {
            fn SystemFunction036(buf: *mut u8, len: u32) -> u8;
        }
        unsafe { SystemFunction036(bytes.as_mut_ptr(), bytes.len() as u32) != 0 }
    };
    #[cfg(not(windows))]
    let ok = std::fs::File::open("/dev/urandom")
        .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut bytes))
        .is_ok();

    let raw = if ok {
        u64::from_le_bytes(bytes)
    } else {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        nanos ^ ((std::process::id() as u64).rotate_left(17))
    };
    let pin = (raw % 90_000_000) + 10_000_000;
    format!("{pin:08}")
}

impl Default for SyncConfig {
    fn default() -> Self {
        Self {
            method: SyncMethod::None,
            auto_sync: false,
            wifi_server_enabled: false,
            wifi_port: DEFAULT_SYNC_PORT,
            wifi_pin: generate_wifi_pin(),
            shared_folder: String::new(),
            github_token: String::new(),
            github_gist_id: String::new(),
            deleted_tombstones: Vec::new(),
            last_sync_at: None,
        }
    }
}

impl SyncConfig {
    pub fn record_deletion(&mut self, id: u128, deleted_at: i64) {
        if let Some(existing) = self.deleted_tombstones.iter_mut().find(|d| d.id == id) {
            if deleted_at > existing.deleted_at {
                existing.deleted_at = deleted_at;
            }
        } else {
            self.deleted_tombstones.push(DeletedTask { id, deleted_at });
        }
        self.prune_tombstones(deleted_at);
    }

    pub fn clear_deletion(&mut self, id: u128) {
        self.deleted_tombstones.retain(|d| d.id != id);
    }

    pub fn prune_tombstones(&mut self, now_ms: i64) {
        self.deleted_tombstones
            .retain(|d| now_ms.saturating_sub(d.deleted_at) <= TOMBSTONE_TTL_MS);
    }
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct SyncPayload {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub tasks: Vec<Task>,
    #[serde(default)]
    pub deleted: Vec<DeletedTask>,
    #[serde(default)]
    pub custom_tags: Vec<CustomTag>,
    #[serde(default)]
    pub streak_days: u32,
    #[serde(default)]
    pub last_completed_date: Option<String>,
    #[serde(default)]
    pub completed_history: Vec<String>,
}

/// Merges custom tags and streak/history metadata cleanly across devices.
pub fn merge_sync_metadata(
    local_tags: &[CustomTag],
    remote_tags: &[CustomTag],
    local_streak: u32,
    remote_streak: u32,
    local_last_date: Option<&str>,
    remote_last_date: Option<&str>,
    local_history: &[String],
    remote_history: &[String],
) -> (Vec<CustomTag>, u32, Option<String>, Vec<String>) {
    let mut tags = local_tags.to_vec();
    for rt in remote_tags {
        if !rt.name.trim().is_empty()
            && !tags
                .iter()
                .any(|t| t.name.eq_ignore_ascii_case(&rt.name))
        {
            tags.push(rt.clone());
        }
    }

    let (streak, last_date) = match (local_last_date, remote_last_date) {
        (Some(l), Some(r)) if r > l => (remote_streak.max(local_streak), Some(r.to_string())),
        (Some(l), Some(r)) if l > r => (local_streak.max(remote_streak), Some(l.to_string())),
        (Some(l), _) => (local_streak.max(remote_streak), Some(l.to_string())),
        (None, Some(r)) => (remote_streak, Some(r.to_string())),
        (None, None) => (local_streak.max(remote_streak), None),
    };

    // Merge history keeping max per-day count so duplicate syncs never double-count.
    let mut local_counts: HashMap<String, usize> = HashMap::new();
    for d in local_history {
        *local_counts.entry(d.clone()).or_insert(0) += 1;
    }
    let mut remote_counts: HashMap<String, usize> = HashMap::new();
    for d in remote_history {
        *remote_counts.entry(d.clone()).or_insert(0) += 1;
    }
    let mut all_days: Vec<String> = local_counts
        .keys()
        .chain(remote_counts.keys())
        .cloned()
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    all_days.sort();
    let mut history = Vec::new();
    for day in all_days {
        let c = local_counts
            .get(&day)
            .copied()
            .unwrap_or(0)
            .max(remote_counts.get(&day).copied().unwrap_or(0));
        for _ in 0..c {
            history.push(day.clone());
        }
    }
    if history.len() > 400 {
        let drain = history.len() - 400;
        history.drain(0..drain);
    }

    (tags, streak, last_date, history)
}

pub fn parse_sync_payload(raw: &str) -> Result<SyncPayload, String> {
    let trimmed = raw.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Ok(SyncPayload {
            version: 1,
            ..Default::default()
        });
    }
    if trimmed.starts_with('[') {
        let tasks = serde_json::from_str::<Vec<Task>>(trimmed)
            .map_err(|e| format!("Invalid tasks array JSON: {e}"))?;
        return Ok(SyncPayload {
            version: 1,
            tasks,
            ..Default::default()
        });
    }
    serde_json::from_str::<SyncPayload>(trimmed)
        .map_err(|e| format!("Invalid sync payload JSON: {e}"))
}

/// Deterministic two-way merge using per-task `updated_at` timestamps and deletion tombstones.
pub fn merge_sync_payloads(
    local_tasks: &[Task],
    local_deleted: &[DeletedTask],
    remote_tasks: &[Task],
    remote_deleted: &[DeletedTask],
    now_ms: i64,
) -> (Vec<Task>, Vec<DeletedTask>) {
    let mut del_map: HashMap<u128, i64> = HashMap::new();
    for d in local_deleted.iter().chain(remote_deleted.iter()) {
        let entry = del_map.entry(d.id).or_insert(d.deleted_at);
        if d.deleted_at > *entry {
            *entry = d.deleted_at;
        }
    }
    del_map.retain(|_, &mut ts| now_ms.saturating_sub(ts) <= TOMBSTONE_TTL_MS);

    let mut local_map: HashMap<u128, &Task> = HashMap::new();
    for t in local_tasks {
        local_map.insert(t.id, t);
    }
    let mut remote_map: HashMap<u128, &Task> = HashMap::new();
    for t in remote_tasks {
        remote_map.insert(t.id, t);
    }

    let mut merged: Vec<Task> = Vec::new();
    let mut seen: HashSet<u128> = HashSet::new();

    // New remote tasks first so newly added phone tasks show at the top.
    for rt in remote_tasks {
        if !local_map.contains_key(&rt.id) && seen.insert(rt.id) {
            let deleted_at = del_map.get(&rt.id).copied().unwrap_or(-1);
            if deleted_at <= rt.updated_at {
                merged.push(rt.clone());
            }
        }
    }

    // Preserve local order for existing tasks, picking whichever copy is newer.
    for lt in local_tasks {
        if !seen.insert(lt.id) {
            continue;
        }
        let chosen = match remote_map.get(&lt.id) {
            Some(&rt) if rt.updated_at > lt.updated_at => rt,
            _ => lt,
        };
        let deleted_at = del_map.get(&chosen.id).copied().unwrap_or(-1);
        if deleted_at <= chosen.updated_at {
            merged.push(chosen.clone());
        }
    }

    let mut merged_deleted: Vec<DeletedTask> = del_map
        .into_iter()
        .map(|(id, deleted_at)| DeletedTask { id, deleted_at })
        .collect();
    merged_deleted.sort_by_key(|d| d.id);

    (merged, merged_deleted)
}

pub fn is_safe_attachment_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
        && name.len() <= 180
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
}

pub fn is_allowed_image_filename(name: &str) -> bool {
    if !is_safe_attachment_name(name) {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    matches!(
        lower.rsplit_once('.').map(|(_, ext)| ext),
        Some("png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp")
    )
}

pub fn is_valid_gist_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn is_safe_web_url(url: &str) -> bool {
    let t = url.trim();
    if t.is_empty() || t.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let Some(rest) = t
        .strip_prefix("https://")
        .or_else(|| t.strip_prefix("http://"))
    else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    !host.is_empty() && host.contains('.') && !host.contains('@')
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
    pub sync: SyncConfig,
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
            sync: SyncConfig::default(),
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

pub fn get_attachments_dir() -> PathBuf {
    get_data_dir().join("attachments")
}

pub fn get_cache_dir() -> PathBuf {
    get_data_dir().join("cache")
}

pub fn is_supported_image_path(path: &std::path::Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .as_deref(),
        Some("png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp")
    )
}

pub fn copy_image_into_attachments(
    src: &std::path::Path,
    task_id: u128,
    img_id: u128,
) -> Result<TaskImage, String> {
    if !is_supported_image_path(src) {
        return Err("Unsupported image type (use PNG, JPG, WEBP, GIF, or BMP)".to_string());
    }
    let dir = get_attachments_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Cannot create attachments folder: {e}"))?;
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_else(|| "png".to_string());
    let name = src
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("image")
        .to_string();
    let file = format!("{task_id}-{img_id}.{ext}");
    let dest = dir.join(&file);
    fs::copy(src, &dest).map_err(|e| format!("Failed to copy image: {e}"))?;
    Ok(TaskImage {
        id: img_id,
        name,
        file,
    })
}

pub fn save_rgba_image_into_attachments(
    width: usize,
    height: usize,
    rgba: &[u8],
    task_id: u128,
    img_id: u128,
) -> Result<TaskImage, String> {
    let dir = get_attachments_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Cannot create attachments folder: {e}"))?;
    let file = format!("{task_id}-{img_id}.png");
    let dest = dir.join(&file);
    let img_buf: image::RgbaImage = image::RgbaImage::from_raw(
        width as u32,
        height as u32,
        rgba.to_vec(),
    )
    .ok_or_else(|| "Invalid clipboard image buffer".to_string())?;
    img_buf
        .save_with_format(&dest, image::ImageFormat::Png)
        .map_err(|e| format!("Failed to save clipboard image: {e}"))?;
    Ok(TaskImage {
        id: img_id,
        name: format!("pasted-{}.png", Local::now().format("%H%M%S")),
        file,
    })
}

pub fn delete_attachment_file(file: &str) {
    let p = get_attachments_dir().join(file);
    let _ = fs::remove_file(p);
}

/// Removes files inside `attachments/` not referenced by any task and older than 10 seconds.
pub fn cleanup_orphaned_attachments(tasks: &[Task]) -> usize {
    let dir = get_attachments_dir();
    let Ok(entries) = fs::read_dir(&dir) else {
        return 0;
    };
    let referenced: HashSet<&str> = tasks
        .iter()
        .flat_map(|t| t.images.iter().map(|i| i.file.as_str()))
        .collect();
    let now = SystemTime::now();
    let mut removed = 0usize;
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !is_safe_attachment_name(name) || referenced.contains(name) {
            continue;
        }
        let old_enough = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|m| now.duration_since(m).ok())
            .is_some_and(|age| age.as_secs() >= 10);
        if old_enough && fs::remove_file(&p).is_ok() {
            removed += 1;
        }
    }
    removed
}

pub fn normalize_url(raw: &str) -> Option<String> {
    let t = raw.trim();
    if t.is_empty() || t.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let candidate = if t.starts_with("https://") || t.starts_with("http://") {
        t.to_string()
    } else if t.contains('.') && !t.contains(':') {
        format!("https://{t}")
    } else {
        return None;
    };
    is_safe_web_url(&candidate).then_some(candidate)
}

pub fn url_domain(url: &str) -> String {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    host.strip_prefix("www.")
        .or_else(|| host.strip_prefix("m."))
        .unwrap_or(host)
        .to_ascii_lowercase()
}

pub fn is_valid_yt_id(s: &str) -> bool {
    s.len() == 11
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub fn extract_youtube_id(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    let (host_raw, path_and_query) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx + 1..]),
        None => return None,
    };
    let host = host_raw.to_ascii_lowercase();

    if host == "youtu.be" || host == "www.youtu.be" {
        let id = path_and_query.split(['?', '#', '/']).next().unwrap_or("");
        return is_valid_yt_id(id).then(|| id.to_string());
    }

    if host == "youtube.com"
        || host == "www.youtube.com"
        || host == "m.youtube.com"
        || host == "music.youtube.com"
        || host == "youtube-nocookie.com"
        || host == "www.youtube-nocookie.com"
    {
        for prefix in ["shorts/", "embed/", "live/", "v/"] {
            if let Some(after) = path_and_query.strip_prefix(prefix) {
                let id = after.split(['?', '#', '/', '&']).next().unwrap_or("");
                if is_valid_yt_id(id) {
                    return Some(id.to_string());
                }
            }
        }
        if let Some(q_idx) = path_and_query.find('?') {
            let query = path_and_query[q_idx + 1..].split('#').next().unwrap_or("");
            for pair in query.split('&') {
                if let Some(v) = pair.strip_prefix("v=") {
                    let id = &v[..v.len().min(11)];
                    if is_valid_yt_id(id) {
                        return Some(id.to_string());
                    }
                }
            }
        }
    }

    None
}

pub fn extract_urls_from_text(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for token in text.split_whitespace() {
        let trimmed = token
            .trim_start_matches(['(', '[', '{', '<', '"', '\''])
            .trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '}', '>', '"', '\'']);
        if (trimmed.starts_with("https://") || trimmed.starts_with("http://"))
            && normalize_url(trimmed).is_some()
            && !out.iter().any(|u: &String| u.eq_ignore_ascii_case(trimmed))
        {
            out.push(trimmed.to_string());
        }
    }
    out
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

    #[test]
    fn parses_youtube_ids_and_urls() {
        assert_eq!(
            extract_youtube_id("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=12s").as_deref(),
            Some("dQw4w9WgXcQ")
        );
        assert_eq!(
            extract_youtube_id("https://youtu.be/dQw4w9WgXcQ?si=abc").as_deref(),
            Some("dQw4w9WgXcQ")
        );
        assert_eq!(
            extract_youtube_id("https://www.youtube.com/shorts/dQw4w9WgXcQ").as_deref(),
            Some("dQw4w9WgXcQ")
        );
        assert_eq!(
            extract_youtube_id("https://www.youtube.com/embed/dQw4w9WgXcQ").as_deref(),
            Some("dQw4w9WgXcQ")
        );
        assert_eq!(extract_youtube_id("https://example.com/watch?v=dQw4w9WgXcQ"), None);
        assert_eq!(
            normalize_url("youtu.be/dQw4w9WgXcQ").as_deref(),
            Some("https://youtu.be/dQw4w9WgXcQ")
        );
        let urls = extract_urls_from_text("Check (https://youtu.be/dQw4w9WgXcQ), and https://rust-lang.org.");
        assert_eq!(
            urls,
            vec![
                "https://youtu.be/dQw4w9WgXcQ".to_string(),
                "https://rust-lang.org".to_string()
            ]
        );
    }

    #[test]
    fn merge_sync_respects_updated_at_and_tombstones() {
        let mk = |id, text: &str, updated_at| Task {
            id,
            text: text.to_string(),
            completed: false,
            due_at: None,
            notified: false,
            priority: Priority::Medium,
            category: String::new(),
            recurrence: Recurrence::None,
            notes: String::new(),
            subtasks: Vec::new(),
            images: Vec::new(),
            links: Vec::new(),
            updated_at,
        };
        let local = vec![mk(1, "Old local", 100), mk(2, "Keep local", 200)];
        let remote = vec![mk(1, "New remote", 300), mk(3, "From phone", 250)];
        let local_del = vec![DeletedTask {
            id: 2,
            deleted_at: 250,
        }];
        let (merged, del) = merge_sync_payloads(&local, &local_del, &remote, &[], 500);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].id, 3);
        assert_eq!(merged[1].id, 1);
        assert_eq!(merged[1].text, "New remote");
        assert_eq!(del.len(), 1);
        assert_eq!(del[0].id, 2);
        assert!(is_safe_attachment_name("123-456.png"));
        assert!(!is_safe_attachment_name("../secret.txt"));
        assert!(!is_safe_attachment_name("sub/a.png"));
    }

    #[test]
    fn security_validators_block_unsafe_inputs() {
        assert!(is_allowed_image_filename("task-1.png"));
        assert!(is_allowed_image_filename("photo.JPEG"));
        assert!(!is_allowed_image_filename("payload.exe"));
        assert!(!is_allowed_image_filename("../evil.png"));
        assert!(!is_allowed_image_filename("noext"));

        assert!(is_safe_web_url("https://youtu.be/dQw4w9WgXcQ"));
        assert!(is_safe_web_url("http://example.com/page"));
        assert!(!is_safe_web_url("file:///C:/Windows/System32/cmd.exe"));
        assert!(!is_safe_web_url("javascript:alert(1)"));
        assert!(!is_safe_web_url("https://user@evil.com/x"));
        assert!(!is_safe_web_url("https://example.com/\r\nbad"));
        assert_eq!(normalize_url("file:///etc/passwd"), None);

        assert!(is_valid_gist_id("0123456789abcdefABCDEF"));
        assert!(!is_valid_gist_id("abc/../../user"));
        assert!(!is_valid_gist_id("abc\" \noutput=/tmp/x"));

        let pin = generate_wifi_pin();
        assert_eq!(pin.len(), 8);
        assert!(pin.bytes().all(|b| b.is_ascii_digit()));
    }
}
