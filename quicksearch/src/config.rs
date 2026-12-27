use crate::model::{is_secondary_app, EntryKind, IndexEntry};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

fn default_true() -> bool {
    true
}

fn default_hotkey() -> String {
    "Alt+Space".to_string()
}

fn default_ignore_dirs() -> Vec<String> {
    vec![
        ".git".into(),
        "node_modules".into(),
        "target".into(),
        ".venv".into(),
        "venv".into(),
        "__pycache__".into(),
        "AppData".into(),
        "$RECYCLE.BIN".into(),
        "System Volume Information".into(),
        ".cache".into(),
        ".cargo".into(),
        "dist".into(),
        "build".into(),
        "obj".into(),
        ".next".into(),
    ]
}

fn default_max_depth() -> usize {
    6
}

fn default_max_files() -> usize {
    50_000
}

fn default_max_results() -> usize {
    8
}

fn default_search_debounce_ms() -> u32 {
    180
}

/// Runtime configuration stored at `%LocalAppData%\quicksearch\config.toml`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    #[serde(default = "default_hotkey")]
    pub hotkey: String,
    #[serde(default)]
    pub search_roots: Vec<String>,
    #[serde(default = "default_ignore_dirs")]
    pub ignore_dirs: Vec<String>,
    #[serde(default = "default_max_depth")]
    pub max_depth: usize,
    #[serde(default = "default_max_files")]
    pub max_files: usize,
    #[serde(default = "default_max_results")]
    pub max_results: usize,
    #[serde(default = "default_search_debounce_ms")]
    pub search_debounce_ms: u32,
    #[serde(default = "default_true")]
    pub enable_web_fallback: bool,
    #[serde(default)]
    pub file_explorer: String,
    #[serde(default = "default_true")]
    pub intercept_win_key: bool,
    #[serde(default = "default_true")]
    pub intercept_win_s: bool,
    #[serde(default = "default_true")]
    pub intercept_win_e: bool,
    #[serde(default = "default_true")]
    pub freeze_windows_search: bool,
    #[serde(default)]
    pub show_tray_icon: bool,
    #[serde(default = "default_true")]
    pub persist_settings: bool,
    #[serde(default)]
    pub use_usn_journal: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            hotkey: default_hotkey(),
            search_roots: Vec::new(),
            ignore_dirs: default_ignore_dirs(),
            max_depth: default_max_depth(),
            max_files: default_max_files(),
            max_results: default_max_results(),
            search_debounce_ms: default_search_debounce_ms(),
            enable_web_fallback: true,
            file_explorer: String::new(),
            intercept_win_key: true,
            intercept_win_s: true,
            intercept_win_e: true,
            freeze_windows_search: true,
            show_tray_icon: false,
            persist_settings: true,
            use_usn_journal: false,
        }
    }
}

impl Config {
    /// Directory under `%LocalAppData%\quicksearch` (or fallback in home/temp).
    pub fn data_dir() -> PathBuf {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            return PathBuf::from(local).join("quicksearch");
        }
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join(".config").join("quicksearch");
        }
        std::env::temp_dir().join("quicksearch")
    }

    pub fn config_path() -> PathBuf {
        Self::data_dir().join("config.toml")
    }

    pub fn mru_path() -> PathBuf {
        Self::data_dir().join("mru.json")
    }

    pub fn pinned_path() -> PathBuf {
        Self::data_dir().join("pinned.json")
    }

    pub fn app_folders_path() -> PathBuf {
        Self::data_dir().join("app_folders.json")
    }

    pub fn clipboard_pins_path() -> PathBuf {
        Self::data_dir().join("clipboard_pins.json")
    }

    pub fn index_cache_path() -> PathBuf {
        Self::data_dir().join("index_cache.json")
    }

    pub fn recently_installed_path() -> PathBuf {
        Self::data_dir().join("recently_installed.json")
    }

    /// Loads config from disk or writes defaults on first run.
    pub fn load_or_create() -> Self {
        let dir = Self::data_dir();
        let _ = fs::create_dir_all(&dir);
        let path = Self::config_path();

        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(cfg) = toml::from_str::<Config>(&raw) {
                return cfg;
            }
        }

        let cfg = Self::default();
        cfg.save();
        cfg
    }

    /// Saves current configuration back to `config.toml`.
    pub fn save(&self) {
        let dir = Self::data_dir();
        let _ = fs::create_dir_all(&dir);
        let path = Self::config_path();
        if let Ok(serialized) = toml::to_string_pretty(self) {
            let header = "# QuickSearch configuration\n\
                          # Hotkey examples: \"Alt+Space\", \"Ctrl+Space\", \"Win+Space\", \"Ctrl+Alt+Space\"\n\
                          # intercept_win_key: solo Windows key opens Rust Start Menu\n\
                          # intercept_win_s / intercept_win_e: route Win+S to QuickSearch and Win+E to Rust Explorer\n\
                          # freeze_windows_search: suspends SearchHost & StartMenuExperienceHost and kills their msedgewebview2 children\n\
                          # show_tray_icon: optional system tray icon (false by default; options remain in footer menu)\n\
                          # persist_settings: automatically keeps taskbar search & folder handler settings intact after restarts/updates\n\
                          # use_usn_journal: opt-in NTFS MFT USN enumeration when elevated (falls back gracefully when non-admin)\n\n";
            let _ = fs::write(&path, format!("{header}{serialized}"));
        }
    }

    /// Resolves effective file explorer binary (`rust-explorer.exe` next to executable or in
    /// `%LOCALAPPDATA%\WinLite\bin\`, falling back to `explorer.exe` when `None`).
    pub fn resolved_file_explorer(&self) -> Option<String> {
        let trimmed = self.file_explorer.trim();
        if !trimmed.is_empty() {
            let expanded = expand_env_vars(trimmed);
            if Path::new(&expanded).is_file() {
                return Some(expanded);
            }
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let sibling = dir.join("rust-explorer.exe");
                if sibling.is_file() {
                    return Some(sibling.to_string_lossy().to_string());
                }
            }
        }
        if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
            let default_rust_explorer = PathBuf::from(local_app_data)
                .join("WinLite")
                .join("bin")
                .join("rust-explorer.exe");
            if default_rust_explorer.is_file() {
                return Some(default_rust_explorer.to_string_lossy().to_string());
            }
        }
        None
    }

    /// Resolves effective directory roots to index.
    pub fn resolved_roots(&self) -> Vec<PathBuf> {
        if !self.search_roots.is_empty() {
            return self
                .search_roots
                .iter()
                .map(|s| PathBuf::from(expand_env_vars(s)))
                .filter(|p| p.exists())
                .collect();
        }

        let mut roots = Vec::new();
        if let Ok(profile) = std::env::var("USERPROFILE") {
            let base = PathBuf::from(profile);
            for sub in [
                "Desktop",
                "Documents",
                "Downloads",
                "Pictures",
                "Videos",
                "Music",
            ] {
                let candidate = base.join(sub);
                if candidate.is_dir() {
                    roots.push(candidate);
                }
            }
        }

        roots
    }
}

/// Timestamped frecency entry stored in `mru.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrecencyEntry {
    pub count: u32,
    pub last_used: u64,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum CompatMruValue {
    Legacy(u32),
    Frecency(FrecencyEntry),
}

pub fn current_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Parses `mru.json` supporting both legacy `{key: count}` and new `{key: {count, last_used}}` formats.
pub fn parse_mru_json(raw: &str) -> HashMap<String, FrecencyEntry> {
    let Ok(parsed) = serde_json::from_str::<HashMap<String, CompatMruValue>>(raw) else {
        return HashMap::new();
    };
    parsed
        .into_iter()
        .map(|(k, v)| {
            let entry = match v {
                CompatMruValue::Legacy(count) => FrecencyEntry { count, last_used: 0 },
                CompatMruValue::Frecency(e) => e,
            };
            (k, entry)
        })
        .collect()
}

/// Loads persisted frecency/MRU launch counts (backwards-compatible with legacy integer MRU files).
pub fn load_mru() -> HashMap<String, FrecencyEntry> {
    let path = Config::mru_path();
    fs::read_to_string(path)
        .ok()
        .map(|s| parse_mru_json(&s))
        .unwrap_or_default()
}

/// Persists frecency/MRU launch counts.
pub fn save_mru(mru: &HashMap<String, FrecencyEntry>) {
    let dir = Config::data_dir();
    let _ = fs::create_dir_all(&dir);
    if let Ok(json) = serde_json::to_string(mru) {
        let _ = fs::write(Config::mru_path(), json);
    }
}

/// Loads user-pinned Start Menu item names/keys, or returns curated Windows 11 defaults
/// when no saved `pinned.json` exists yet.
pub fn load_pinned() -> Vec<String> {
    if let Ok(raw) = fs::read_to_string(Config::pinned_path()) {
        if let Ok(pins) = serde_json::from_str::<Vec<String>>(&raw) {
            return pins;
        }
    }
    vec![
        "Rust Explorer".into(),
        "Google Chrome".into(),
        "Microsoft Edge".into(),
        "Windows Settings".into(),
        "Windows Terminal".into(),
        "Visual Studio Code".into(),
        "Notepad".into(),
        "Calculator".into(),
        "Task Manager".into(),
        "Microsoft Store".into(),
        "Photos".into(),
        "Snipping Tool".into(),
        "Paint".into(),
        "File Explorer".into(),
        "PowerShell".into(),
        "Control Panel".into(),
    ]
}

/// Persists user-pinned Start Menu items.
pub fn save_pinned(pins: &[String]) {
    let dir = Config::data_dir();
    let _ = fs::create_dir_all(&dir);
    if let Ok(json) = serde_json::to_string_pretty(pins) {
        let _ = fs::write(Config::pinned_path(), json);
    }
}

/// A user-created folder in the Start Menu "All apps" section.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppFolder {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub apps: Vec<String>,
}

/// Loads Start Menu "All apps" folders from disk, returning an empty list if missing or invalid.
pub fn load_app_folders() -> Vec<AppFolder> {
    let Ok(raw) = fs::read_to_string(Config::app_folders_path()) else {
        return Vec::new();
    };
    let Ok(mut folders) = serde_json::from_str::<Vec<AppFolder>>(&raw) else {
        return Vec::new();
    };
    let mut seen = std::collections::HashSet::new();
    folders.retain(|f| {
        let ok = !f.id.trim().is_empty() && !f.name.trim().is_empty();
        ok && seen.insert(f.id.clone())
    });
    folders
}

/// Persists Start Menu "All apps" folders to disk.
pub fn save_app_folders(folders: &[AppFolder]) {
    let dir = Config::data_dir();
    let _ = fs::create_dir_all(&dir);
    if let Ok(json) = serde_json::to_string_pretty(folders) {
        let _ = fs::write(Config::app_folders_path(), json);
    }
}

/// Loads persisted pinned clipboard entries.
pub fn load_clipboard_pins() -> Vec<String> {
    fs::read_to_string(Config::clipboard_pins_path())
        .ok()
        .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
        .unwrap_or_default()
}

/// Persists pinned clipboard entries to disk.
pub fn save_clipboard_pins(pins: &[String]) {
    let dir = Config::data_dir();
    let _ = fs::create_dir_all(&dir);
    if let Ok(json) = serde_json::to_string_pretty(pins) {
        let _ = fs::write(Config::clipboard_pins_path(), json);
    }
}

/// Creates a new folder inserted at index 0 so it appears immediately at the top of "All apps".
/// Removes any `initial_apps` from existing folders first (an app belongs to at most one folder).
/// Returns the newly created folder's `id`.
pub fn create_app_folder(
    folders: &mut Vec<AppFolder>,
    name: &str,
    initial_apps: &[&str],
) -> String {
    let mut n = 1usize;
    let id = loop {
        let candidate = format!("folder-{n}");
        if !folders.iter().any(|f| f.id == candidate) {
            break candidate;
        }
        n += 1;
    };

    let trimmed = name.trim();
    let folder_name = if !trimmed.is_empty() {
        trimmed.to_string()
    } else if !folders
        .iter()
        .any(|f| f.name.eq_ignore_ascii_case("New folder"))
    {
        "New folder".to_string()
    } else {
        let mut idx = 2usize;
        loop {
            let candidate = format!("New folder {idx}");
            if !folders
                .iter()
                .any(|f| f.name.eq_ignore_ascii_case(&candidate))
            {
                break candidate;
            }
            idx += 1;
        }
    };

    let mut apps = Vec::new();
    for &app in initial_apps {
        let clean = app.trim();
        if clean.is_empty() {
            continue;
        }
        remove_app_from_folder(folders, clean);
        if !apps.iter().any(|a: &String| a.eq_ignore_ascii_case(clean)) {
            apps.push(clean.to_string());
        }
    }

    folders.insert(
        0,
        AppFolder {
            id: id.clone(),
            name: folder_name,
            apps,
        },
    );
    id
}

/// Moves `app_name` into the folder with `folder_id` (removing it from any previous folder first).
/// Returns `true` if `folders` changed.
pub fn add_app_to_folder(folders: &mut [AppFolder], folder_id: &str, app_name: &str) -> bool {
    let clean = app_name.trim();
    if clean.is_empty() {
        return false;
    }
    let Some(target_idx) = folders.iter().position(|f| f.id == folder_id) else {
        return false;
    };
    if folders[target_idx]
        .apps
        .iter()
        .any(|a| a.eq_ignore_ascii_case(clean))
    {
        return false;
    }
    for (i, folder) in folders.iter_mut().enumerate() {
        if i != target_idx {
            folder.apps.retain(|a| !a.eq_ignore_ascii_case(clean));
        }
    }
    folders[target_idx].apps.push(clean.to_string());
    true
}

/// Removes `app_name` from whichever folder contains it. Returns `true` if removed.
pub fn remove_app_from_folder(folders: &mut [AppFolder], app_name: &str) -> bool {
    let clean = app_name.trim();
    if clean.is_empty() {
        return false;
    }
    let mut removed = false;
    for folder in folders.iter_mut() {
        let before = folder.apps.len();
        folder.apps.retain(|a| !a.eq_ignore_ascii_case(clean));
        if folder.apps.len() != before {
            removed = true;
        }
    }
    removed
}

/// Renames `folder_id` to `new_name` (trimmed). Rejects blank names. Returns `true` if changed.
pub fn rename_app_folder(folders: &mut [AppFolder], folder_id: &str, new_name: &str) -> bool {
    let clean = new_name.trim();
    if clean.is_empty() {
        return false;
    }
    if let Some(folder) = folders.iter_mut().find(|f| f.id == folder_id) {
        if folder.name != clean {
            folder.name = clean.to_string();
            return true;
        }
    }
    false
}

/// Deletes the folder with `folder_id` (its apps return to the A–Z list). Returns `true` if removed.
pub fn delete_app_folder(folders: &mut Vec<AppFolder>, folder_id: &str) -> bool {
    let before = folders.len();
    folders.retain(|f| f.id != folder_id);
    folders.len() != before
}

/// Looks up the folder currently containing `app_name` (case-insensitive).
pub fn folder_of_app<'a>(folders: &'a [AppFolder], app_name: &str) -> Option<&'a AppFolder> {
    let clean = app_name.trim();
    if clean.is_empty() {
        return None;
    }
    folders
        .iter()
        .find(|f| f.apps.iter().any(|a| a.eq_ignore_ascii_case(clean)))
}

/// Checks whether a stored pin entry matches an app display name (exact first, >=3-char substring fallback).
pub fn pin_matches(pin_entry: &str, app_name: &str) -> bool {
    if pin_entry.eq_ignore_ascii_case(app_name) {
        return true;
    }
    if pin_entry.len() >= 3 {
        let p_low = pin_entry.to_ascii_lowercase();
        let a_low = app_name.to_ascii_lowercase();
        return a_low.contains(&p_low);
    }
    false
}

fn find_pin_index(pins: &[String], app_name: &str) -> Option<usize> {
    if let Some(pos) = pins.iter().position(|p| p.eq_ignore_ascii_case(app_name)) {
        return Some(pos);
    }
    let a_low = app_name.to_ascii_lowercase();
    pins.iter()
        .position(|p| p.len() >= 3 && a_low.contains(&p.to_ascii_lowercase()))
}

/// Removes a matching pin from `pins`. Returns `true` if an entry was removed.
pub fn remove_pin(pins: &mut Vec<String>, app_name: &str) -> bool {
    if let Some(pos) = find_pin_index(pins, app_name) {
        pins.remove(pos);
        return true;
    }
    false
}

/// Reorders a pinned item from `from_idx` to `to_idx`. Returns `true` if `pins` changed.
pub fn reorder_pins(pins: &mut Vec<String>, from_idx: usize, to_idx: usize) -> bool {
    if from_idx >= pins.len() || to_idx >= pins.len() || from_idx == to_idx {
        return false;
    }
    let item = pins.remove(from_idx);
    pins.insert(to_idx, item);
    true
}

/// Moves a matching pinned item to index 0 (front of Pinned grid).
pub fn move_pin_to_front(pins: &mut Vec<String>, app_name: &str) -> bool {
    if let Some(pos) = find_pin_index(pins, app_name) {
        return reorder_pins(pins, pos, 0);
    }
    false
}

fn expand_env_vars(input: &str) -> String {
    let mut out = input.to_string();
    if let Ok(profile) = std::env::var("USERPROFILE") {
        out = out.replace("%USERPROFILE%", &profile);
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        out = out.replace("%LOCALAPPDATA%", &local);
    }
    out
}

pub const MAX_RECENTLY_INSTALLED: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentlyInstalledEntry {
    pub name: String,
    pub launch_target: String,
    pub kind: EntryKind,
    pub installed_at: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecentlyInstalledStore {
    pub initialized: bool,
    pub known_keys: Vec<String>,
    pub items: Vec<RecentlyInstalledEntry>,
}

impl RecentlyInstalledStore {
    pub fn load_from_path(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str::<Self>(&raw).unwrap_or_default()
    }

    pub fn load() -> Self {
        Self::load_from_path(&Config::recently_installed_path())
    }

    pub fn save_to_path(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        fs::write(path, json)
    }

    pub fn save(&self) {
        let _ = self.save_to_path(&Config::recently_installed_path());
    }

    pub fn sync_with_entries(&mut self, entries: &[IndexEntry], now_unix: u64) -> bool {
        let mut current_apps: HashMap<String, &IndexEntry> = HashMap::new();
        for e in entries {
            if !matches!(e.kind, EntryKind::App | EntryKind::UwpApp) {
                continue;
            }
            let key = e.name_lower.trim().to_string();
            if !key.is_empty() {
                current_apps.entry(key).or_insert(e);
            }
        }

        if !self.initialized {
            if current_apps.is_empty() {
                return false;
            }
            let mut keys: Vec<String> = current_apps.into_keys().collect();
            keys.sort();
            keys.dedup();
            self.known_keys = keys;
            self.initialized = true;
            self.items.clear();
            return true;
        }

        let mut changed = false;
        let known_set: HashSet<String> = self.known_keys.iter().cloned().collect();

        let prev_len = self.items.len();
        self.items.retain(|it| {
            let k = it.name.to_lowercase();
            current_apps.contains_key(k.trim())
        });
        if self.items.len() != prev_len {
            changed = true;
        }

        let existing_item_keys: HashSet<String> = self
            .items
            .iter()
            .map(|it| it.name.to_lowercase().trim().to_string())
            .collect();

        let mut known_added = false;
        for (key, entry) in &current_apps {
            if !known_set.contains(key) {
                self.known_keys.push(key.clone());
                known_added = true;
                changed = true;
                if !is_secondary_app(entry) && !existing_item_keys.contains(key) {
                    self.items.push(RecentlyInstalledEntry {
                        name: entry.name.clone(),
                        launch_target: entry.launch_target.clone(),
                        kind: entry.kind,
                        installed_at: now_unix,
                    });
                }
            }
        }

        if known_added {
            self.known_keys.sort();
            self.known_keys.dedup();
        }

        self.items.sort_by(|a, b| {
            b.installed_at
                .cmp(&a.installed_at)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        if self.items.len() > MAX_RECENTLY_INSTALLED {
            self.items.truncate(MAX_RECENTLY_INSTALLED);
            changed = true;
        }
        changed
    }

    pub fn clear_items(&mut self) -> bool {
        if self.items.is_empty() {
            return false;
        }
        self.items.clear();
        true
    }

    pub fn to_index_entries(&self) -> Vec<IndexEntry> {
        self.items
            .iter()
            .map(|it| {
                IndexEntry::new(
                    &it.name,
                    "Recently installed",
                    &it.launch_target,
                    it.kind,
                )
            })
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartMenuAlign {
    Center,
    Left,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartMenuEdge {
    Bottom,
    Top,
}

#[derive(Debug, Deserialize)]
struct TaskbarAnchorToml {
    alignment: Option<String>,
    position: Option<String>,
    height_px: Option<i32>,
}

/// Parses `alignment`, `position`, and `height_px` fields from `rust-taskbar/config.toml`.
pub fn parse_taskbar_anchor_toml(
    raw: &str,
) -> (Option<StartMenuAlign>, Option<StartMenuEdge>, Option<i32>) {
    let Ok(parsed) = toml::from_str::<TaskbarAnchorToml>(raw) else {
        return (None, None, None);
    };
    let align = parsed.alignment.as_deref().and_then(|s| {
        match s.trim().to_ascii_lowercase().as_str() {
            "left" => Some(StartMenuAlign::Left),
            "center" => Some(StartMenuAlign::Center),
            _ => None,
        }
    });
    let edge = parsed.position.as_deref().and_then(|s| {
        match s.trim().to_ascii_lowercase().as_str() {
            "top" => Some(StartMenuEdge::Top),
            "bottom" => Some(StartMenuEdge::Bottom),
            _ => None,
        }
    });
    let height_px = parsed.height_px.map(|h| h.clamp(24, 120));
    (align, edge, height_px)
}

/// Path to `rust-taskbar`'s `config.toml` under `%LocalAppData%\rust-taskbar`.
pub fn taskbar_config_path() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(local).join("rust-taskbar").join("config.toml");
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home)
            .join(".config")
            .join("rust-taskbar")
            .join("config.toml");
    }
    std::env::temp_dir().join("rust-taskbar").join("config.toml")
}

/// Computes the screen-space `(x, y, w, h)` rect for the Start Menu panel inside the safe
/// work area `[work_left..work_right, work_top..work_bottom]`, clamping height so it never
/// overlaps a top- or bottom-docked taskbar.
#[allow(clippy::too_many_arguments)]
pub fn compute_start_menu_rect(
    work_left: i32,
    work_top: i32,
    work_right: i32,
    work_bottom: i32,
    desired_w: i32,
    desired_h: i32,
    min_h: i32,
    margin: i32,
    align: StartMenuAlign,
    edge: StartMenuEdge,
) -> (i32, i32, i32, i32) {
    let total_w = (work_right - work_left).max(1);
    let total_h = (work_bottom - work_top).max(1);
    let max_w = (total_w - margin * 2).max(320.min(total_w));
    let w = desired_w.min(max_w);
    let avail_h = (total_h - margin * 2).max(min_h.min(total_h));
    let h = desired_h.min(avail_h);

    let max_x = (work_right - w - margin).max(work_left);
    let x = match align {
        StartMenuAlign::Left => (work_left + margin).min(max_x),
        StartMenuAlign::Center => {
            (work_left + (total_w - w) / 2).clamp((work_left + margin).min(max_x), max_x)
        }
    };
    let y = match edge {
        StartMenuEdge::Top => (work_top + margin).max(work_top),
        StartMenuEdge::Bottom => (work_bottom - h - margin).max(work_top + margin),
    };
    (x, y, w, h)
}

/// Computes the screen-space `(x, y)` origin for the Start Menu panel inside `work`.
#[allow(clippy::too_many_arguments)]
pub fn compute_start_menu_anchor(
    work_left: i32,
    work_top: i32,
    work_right: i32,
    work_bottom: i32,
    win_w: i32,
    win_h: i32,
    margin: i32,
    align: StartMenuAlign,
    edge: StartMenuEdge,
) -> (i32, i32) {
    let (x, y, _, _) = compute_start_menu_rect(
        work_left,
        work_top,
        work_right,
        work_bottom,
        win_w,
        win_h,
        win_h,
        margin,
        align,
        edge,
    );
    (x, y)
}

#[cfg(test)]
mod tests {
    #[test]
    fn search_debounce_defaults_and_can_be_configured() {
        assert_eq!(Config::default().search_debounce_ms, 180);
        assert_eq!(toml::from_str::<Config>("").unwrap().search_debounce_ms, 180);
        assert_eq!(toml::from_str::<Config>("search_debounce_ms = 0").unwrap().search_debounce_ms, 0);
        assert_eq!(toml::from_str::<Config>("search_debounce_ms = 200").unwrap().search_debounce_ms, 200);
    }

    use super::*;

    #[test]
    fn pin_editing_helpers_work() {
        let mut pins = vec![
            "Rust Explorer".to_string(),
            "Google Chrome".to_string(),
            "Notepad".to_string(),
            "Calculator".to_string(),
        ];

        assert!(pin_matches("Google Chrome", "Google Chrome"));
        assert!(pin_matches("chrome", "Google Chrome"));
        assert!(!pin_matches("x", "Google Chrome"));

        assert!(reorder_pins(&mut pins, 2, 0));
        assert_eq!(pins, vec!["Notepad", "Rust Explorer", "Google Chrome", "Calculator"]);
        assert!(!reorder_pins(&mut pins, 10, 0));
        assert!(!reorder_pins(&mut pins, 1, 1));

        assert!(move_pin_to_front(&mut pins, "Calculator"));
        assert_eq!(pins[0], "Calculator");

        assert!(remove_pin(&mut pins, "google chrome"));
        assert_eq!(pins, vec!["Calculator", "Notepad", "Rust Explorer"]);
        assert!(!remove_pin(&mut pins, "Nonexistent"));
    }

    #[test]
    fn parses_legacy_and_frecency_mru_backwards_compatibly() {
        let raw = r#"{
            "App:notepad.exe": 5,
            "App:code.exe": {"count": 12, "last_used": 1734420000}
        }"#;
        let parsed = parse_mru_json(raw);
        assert_eq!(
            parsed.get("App:notepad.exe"),
            Some(&FrecencyEntry {
                count: 5,
                last_used: 0
            })
        );
        assert_eq!(
            parsed.get("App:code.exe"),
            Some(&FrecencyEntry {
                count: 12,
                last_used: 1734420000
            })
        );
    }

    #[test]
    fn config_defaults_usn_journal_to_false() {
        let cfg = Config::default();
        assert!(!cfg.use_usn_journal);
        let parsed: Config = toml::from_str("").expect("empty toml parses");
        assert!(!parsed.use_usn_journal);
    }

    #[test]
    fn recently_installed_initializes_without_flooding_and_filters_secondary() {
        let lnk = |name: &str, path: &str| IndexEntry::new(name, path, path, EntryKind::App);
        let base = vec![
            lnk(
                "Google Chrome",
                r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Google Chrome.lnk",
            ),
            lnk(
                "Spotify",
                r"C:\Users\me\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Spotify.lnk",
            ),
        ];

        let mut store = RecentlyInstalledStore::default();
        assert!(!store.sync_with_entries(&[], 100));
        assert!(!store.initialized);

        assert!(store.sync_with_entries(&base, 100));
        assert!(store.initialized);
        assert!(store.items.is_empty());

        let mut with_new = base.clone();
        with_new.push(lnk(
            "Discord",
            r"C:\Users\me\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Discord.lnk",
        ));
        with_new.push(lnk(
            "Uninstall Discord",
            r"C:\Users\me\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Uninstall Discord.lnk",
        ));
        assert!(store.sync_with_entries(&with_new, 200));
        assert_eq!(store.items.len(), 1);
        assert_eq!(store.items[0].name, "Discord");

        // Clearing keeps known_keys so re-syncing does not re-add Discord
        assert!(store.clear_items());
        assert!(!store.sync_with_entries(&with_new, 210));
        assert!(store.items.is_empty());

        // A genuinely newer app still appears, newest first, capped at MAX_RECENTLY_INSTALLED
        for i in 0..8 {
            with_new.push(lnk(
                &format!("App {i}"),
                &format!(r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\App {i}.lnk"),
            ));
        }
        assert!(store.sync_with_entries(&with_new, 300));
        assert_eq!(store.items.len(), MAX_RECENTLY_INSTALLED);

        // Removing an app prunes it from items
        let removed_name = store.items[0].name.clone();
        with_new.retain(|e| e.name != removed_name);
        assert!(store.sync_with_entries(&with_new, 310));
        assert!(store.items.iter().all(|it| it.name != removed_name));

        // JSON roundtrip
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("qs_recent_test_{stamp}.json"));
        store.save_to_path(&path).unwrap();
        let loaded = RecentlyInstalledStore::load_from_path(&path);
        let _ = fs::remove_file(&path);
        assert_eq!(loaded, store);
    }

    #[test]
    fn app_folders_crud_and_roundtrip() {
        let mut folders = Vec::new();
        let f1 = create_app_folder(&mut folders, "", &["Chrome", "chrome", "Edge"]);
        assert_eq!(f1, "folder-1");
        assert_eq!(folders[0].name, "New folder");
        assert_eq!(folders[0].apps, vec!["Chrome", "Edge"]);

        let f2 = create_app_folder(&mut folders, "  ", &["edge", "Discord"]);
        assert_eq!(f2, "folder-2");
        assert_eq!(folders[0].id, "folder-2");
        assert_eq!(folders[0].name, "New folder 2");
        assert_eq!(folders[0].apps, vec!["edge", "Discord"]);
        // Edge was moved out of folder-1 automatically
        assert_eq!(folder_of_app(&folders, "Edge").map(|f| f.id.as_str()), Some("folder-2"));
        assert_eq!(folders[1].apps, vec!["Chrome"]);

        assert!(rename_app_folder(&mut folders, &f2, "  Chat & Web "));
        assert_eq!(folders[0].name, "Chat & Web");
        assert!(!rename_app_folder(&mut folders, &f2, "   "));
        assert!(!rename_app_folder(&mut folders, &f2, "Chat & Web"));

        assert!(add_app_to_folder(&mut folders, &f1, "Discord"));
        assert!(!add_app_to_folder(&mut folders, &f1, "discord"));
        assert_eq!(folder_of_app(&folders, "Discord").map(|f| f.id.as_str()), Some("folder-1"));
        assert_eq!(folders[0].apps, vec!["edge"]);

        assert!(remove_app_from_folder(&mut folders, "EDGE"));
        assert!(folder_of_app(&folders, "edge").is_none());
        assert!(!remove_app_from_folder(&mut folders, "missing"));

        let json = serde_json::to_string_pretty(&folders).unwrap();
        let decoded: Vec<AppFolder> = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, folders);

        assert!(delete_app_folder(&mut folders, &f1));
        assert!(!delete_app_folder(&mut folders, "nonexistent"));
        assert_eq!(folders.len(), 1);
    }

    #[test]
    fn taskbar_anchor_parsing_and_positioning_work() {
        assert_eq!(
            parse_taskbar_anchor_toml("alignment = \"left\"\nposition = \"top\"\nheight_px = 48\n"),
            (Some(StartMenuAlign::Left), Some(StartMenuEdge::Top), Some(48))
        );
        assert_eq!(
            parse_taskbar_anchor_toml("alignment = \"Center\"\nposition = \"bottom\"\nheight_px = 500\n"),
            (Some(StartMenuAlign::Center), Some(StartMenuEdge::Bottom), Some(120))
        );
        assert_eq!(parse_taskbar_anchor_toml(""), (None, None, None));
        assert_eq!(parse_taskbar_anchor_toml("= invalid ="), (None, None, None));

        // 1920x1032 work area, 660x740 panel, 12px margin
        assert_eq!(
            compute_start_menu_rect(0, 0, 1920, 1032, 660, 740, 360, 12, StartMenuAlign::Left, StartMenuEdge::Bottom),
            (12, 280, 660, 740)
        );
        assert_eq!(
            compute_start_menu_rect(0, 0, 1920, 1032, 660, 740, 360, 12, StartMenuAlign::Center, StartMenuEdge::Bottom),
            (630, 280, 660, 740)
        );
        assert_eq!(
            compute_start_menu_rect(0, 48, 1920, 1080, 660, 740, 360, 12, StartMenuAlign::Left, StartMenuEdge::Top),
            (12, 60, 660, 740)
        );
        assert_eq!(
            compute_start_menu_rect(0, 48, 1920, 1080, 660, 740, 360, 12, StartMenuAlign::Center, StartMenuEdge::Top),
            (630, 60, 660, 740)
        );
        // Top taskbar on shorter screen (1440x900 with 65px top bar, 870px desired panel height)
        // must never push y above work_top + margin and must clamp height to fit safely.
        assert_eq!(
            compute_start_menu_rect(0, 65, 1440, 900, 664, 870, 360, 12, StartMenuAlign::Center, StartMenuEdge::Top),
            (388, 77, 664, 811)
        );
        // Small monitor clamping
        assert_eq!(
            compute_start_menu_rect(0, 0, 640, 480, 660, 740, 360, 12, StartMenuAlign::Left, StartMenuEdge::Bottom),
            (12, 12, 616, 456)
        );
    }
}
