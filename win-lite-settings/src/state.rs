use quicksearch::config::Config as QuickSearchConfig;
use rust_explorer::window_state::{
    load_window_state, save_window_state, WindowState, DEFAULT_HEIGHT, DEFAULT_WIDTH, MAX_ZOOM,
    MIN_ZOOM,
};
use rust_taskbar::config::{AppAlignment, Config as TaskbarConfig, TaskbarPosition, TrayMode};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use win_lite_core::i18n::{load_language_setting, save_language_setting, tr, LanguageSetting};
use win_lite_core::theme::{
    load_shared_theme_preset, reload_custom_theme, save_custom_theme, save_shared_theme_preset,
    CustomThemeConfig, ThemePreset,
};

pub const SUITE_VERSION: &str = "0.4.6";
pub const RELEASES_PAGE_URL: &str = "https://github.com/Watchdogitsme/Win-lite/releases/latest";

/// Strict relative-path allowlist under `%LOCALAPPDATA%` for suite backup/restore.
pub const BACKUP_ALLOWLIST: &[&str] = &[
    "win-lite/theme.json",
    "win-lite/custom_theme.json",
    "win-lite/language.json",
    "quicksearch/config.toml",
    "quicksearch/pinned.json",
    "quicksearch/app_folders.json",
    "quicksearch/clipboard_pins.json",
    "rust-taskbar/config.toml",
    "rust-taskbar/pinned.json",
    "rust-taskbar/radio_favorites.json",
    "rust-explorer/window_state.json",
    "rust-explorer/quick_access.json",
];

pub const CUSTOM_BASE_SWATCHES: &[(&str, u32, bool)] = &[
    ("Midnight", 0x0E1320, false),
    ("Obsidian", 0x000000, false),
    ("Slate", 0x161B26, false),
    ("Ocean", 0x091826, false),
    ("Forest", 0x0B1A14, false),
    ("Plum", 0x1B1024, false),
    ("Wine", 0x1F0F16, false),
    ("Charcoal", 0x1B1917, false),
    ("Porcelain", 0xF6F9FF, true),
    ("Warm Paper", 0xFAF6F0, true),
];

pub const CUSTOM_ACCENT_SWATCHES: &[(&str, u32)] = &[
    ("Sky", 0x38BDF8),
    ("Cobalt", 0x3B82F6),
    ("Indigo", 0x6366F1),
    ("Violet", 0xA855F7),
    ("Pink", 0xEC4899),
    ("Rose", 0xF43F5E),
    ("Amber", 0xF59E0B),
    ("Emerald", 0x10B981),
    ("Teal", 0x14B8A6),
    ("Silver", 0xE2E8F0),
];

pub const QUICKSEARCH_HOTKEYS: &[&str] = &["Alt+Space", "Ctrl+Space", "Win+Q"];
pub const TASKBAR_HEIGHT_MIN: i32 = 36;
pub const TASKBAR_HEIGHT_MAX: i32 = 64;
pub const TASKBAR_HEIGHT_STEP: i32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    Appearance,
    QuickSearch,
    Taskbar,
    Explorer,
    System,
}

impl SettingsTab {
    pub const ALL: &'static [SettingsTab] = &[
        SettingsTab::Appearance,
        SettingsTab::QuickSearch,
        SettingsTab::Taskbar,
        SettingsTab::Explorer,
        SettingsTab::System,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            SettingsTab::Appearance => "Appearance",
            SettingsTab::QuickSearch => "QuickSearch",
            SettingsTab::Taskbar => "Taskbar",
            SettingsTab::Explorer => "Explorer",
            SettingsTab::System => "System & RAM",
        }
    }

    pub fn tr_label(self) -> String {
        match self {
            SettingsTab::Appearance => tr("settings.tab_appearance", "Appearance"),
            SettingsTab::QuickSearch => tr("settings.tab_quicksearch", "QuickSearch"),
            SettingsTab::Taskbar => tr("settings.tab_taskbar", "Taskbar"),
            SettingsTab::Explorer => tr("settings.tab_explorer", "Explorer"),
            SettingsTab::System => tr("settings.tab_system", "System & RAM"),
        }
    }

    pub const fn subtitle(self) -> &'static str {
        match self {
            SettingsTab::Appearance => "Shared theme presets, glass material & live suite sync",
            SettingsTab::QuickSearch => "Hotkey, Windows key hooks, indexing & guardian",
            SettingsTab::Taskbar => "Layout, clock, tray indicators & widgets guardian",
            SettingsTab::Explorer => "Default zoom, window geometry & quick launch",
            SettingsTab::System => "Live suite RAM usage, startup entries & launchers",
        }
    }

    pub fn tr_subtitle(self) -> String {
        match self {
            SettingsTab::Appearance => tr(
                "settings.sub_appearance",
                "Shared theme presets, language & live suite sync",
            ),
            SettingsTab::QuickSearch => tr(
                "settings.sub_quicksearch",
                "Hotkey, Windows key hooks, indexing & guardian",
            ),
            SettingsTab::Taskbar => tr(
                "settings.sub_taskbar",
                "Layout, clock, tray indicators & widgets guardian",
            ),
            SettingsTab::Explorer => tr(
                "settings.sub_explorer",
                "Default zoom, window geometry & quick launch",
            ),
            SettingsTab::System => tr(
                "settings.sub_system",
                "Live suite RAM usage, startup entries & launchers",
            ),
        }
    }

    pub const fn glyph(self) -> &'static str {
        match self {
            SettingsTab::Appearance => "\u{E790}",  // Color
            SettingsTab::QuickSearch => "\u{E721}", // Search
            SettingsTab::Taskbar => "\u{E75B}",     // DockBottom
            SettingsTab::Explorer => "\u{E8B7}",    // Folder
            SettingsTab::System => "\u{E950}",      // SpeedHigh / Telemetry
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "appearance" | "theme" | "themes" => Some(SettingsTab::Appearance),
            "quicksearch" | "search" | "spotlight" => Some(SettingsTab::QuickSearch),
            "taskbar" | "bar" => Some(SettingsTab::Taskbar),
            "explorer" | "files" => Some(SettingsTab::Explorer),
            "system" | "ram" | "startup" => Some(SettingsTab::System),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SuiteSettings {
    pub theme: ThemePreset,
    pub custom_theme: CustomThemeConfig,
    pub language: LanguageSetting,
    pub quicksearch: QuickSearchConfig,
    pub taskbar: TaskbarConfig,
    pub explorer: WindowState,
}

impl Default for SuiteSettings {
    fn default() -> Self {
        Self {
            theme: ThemePreset::default(),
            custom_theme: CustomThemeConfig::default(),
            language: LanguageSetting::Auto,
            quicksearch: QuickSearchConfig::default(),
            taskbar: TaskbarConfig::default(),
            explorer: WindowState::default(),
        }
    }
}

impl SuiteSettings {
    pub fn load() -> Self {
        let theme = load_shared_theme_preset().unwrap_or_default();
        let custom_theme = reload_custom_theme();
        let language = load_language_setting();
        let quicksearch = QuickSearchConfig::load_or_create();
        let taskbar = TaskbarConfig::load_or_create();
        let mut explorer = load_window_state().unwrap_or_default();
        explorer.theme = theme;
        Self {
            theme,
            custom_theme,
            language,
            quicksearch,
            taskbar,
            explorer,
        }
    }

    pub fn save_language(&mut self, setting: LanguageSetting) {
        self.language = setting.clone();
        save_language_setting(&setting);
    }

    pub fn save_theme(&mut self, preset: ThemePreset) {
        self.theme = preset;
        self.explorer.theme = preset;
        save_shared_theme_preset(preset);
        save_window_state(&self.explorer);
    }

    pub fn save_custom(&mut self, activate: bool) {
        self.custom_theme.panel_hex = CustomThemeConfig::derive_panel_hex(
            self.custom_theme.base_hex,
            self.custom_theme.light_mode,
        );
        self.custom_theme.opacity_pct = self.custom_theme.opacity_pct.clamp(10, 100);
        save_custom_theme(&self.custom_theme);
        if activate {
            self.save_theme(ThemePreset::Custom);
        }
    }

    pub fn save_quicksearch(&self) {
        self.quicksearch.save();
    }

    pub fn save_taskbar(&self) {
        self.taskbar.save();
    }

    pub fn save_explorer(&self) {
        save_window_state(&self.explorer);
    }

    pub fn reset_explorer_geometry(&mut self) {
        self.explorer.left = 0;
        self.explorer.top = 0;
        self.explorer.width = DEFAULT_WIDTH;
        self.explorer.height = DEFAULT_HEIGHT;
        self.explorer.maximized = false;
    }
}

pub fn cycle_hotkey(current: &str) -> String {
    let idx = QUICKSEARCH_HOTKEYS
        .iter()
        .position(|h| h.eq_ignore_ascii_case(current.trim()));
    match idx {
        Some(i) => QUICKSEARCH_HOTKEYS[(i + 1) % QUICKSEARCH_HOTKEYS.len()].to_string(),
        None => QUICKSEARCH_HOTKEYS[0].to_string(),
    }
}

pub fn clamp_taskbar_height(h: i32) -> i32 {
    h.clamp(TASKBAR_HEIGHT_MIN, TASKBAR_HEIGHT_MAX)
}

pub fn step_taskbar_height(current: i32, delta: i32) -> i32 {
    clamp_taskbar_height(current + delta * TASKBAR_HEIGHT_STEP)
}

pub fn toggle_taskbar_position(pos: TaskbarPosition) -> TaskbarPosition {
    match pos {
        TaskbarPosition::Bottom => TaskbarPosition::Top,
        TaskbarPosition::Top => TaskbarPosition::Bottom,
    }
}

pub fn toggle_taskbar_alignment(align: AppAlignment) -> AppAlignment {
    match align {
        AppAlignment::Center => AppAlignment::Left,
        AppAlignment::Left => AppAlignment::Center,
    }
}

pub fn cycle_tray_mode(mode: TrayMode) -> TrayMode {
    match mode {
        TrayMode::Hybrid => TrayMode::NativeOverflow,
        TrayMode::NativeOverflow => TrayMode::Server,
        TrayMode::Server => TrayMode::Hybrid,
    }
}

pub fn tray_mode_label(mode: TrayMode) -> &'static str {
    match mode {
        TrayMode::Hybrid => "Hybrid",
        TrayMode::NativeOverflow => "Native Overflow",
        TrayMode::Server => "Standalone Server",
    }
}

pub fn step_explorer_zoom(current: f32, delta: f32) -> f32 {
    ((current + delta) * 100.0).round() / 100.0
}

pub fn clamp_explorer_zoom(zoom: f32) -> f32 {
    zoom.clamp(MIN_ZOOM, MAX_ZOOM)
}

pub fn step_quicksearch_depth(current: usize, delta: i32) -> usize {
    (current as i32 + delta).clamp(3, 8) as usize
}

pub fn step_quicksearch_results(current: usize, delta: i32) -> usize {
    (current as i32 + delta).clamp(8, 24) as usize
}

pub fn step_custom_opacity(current: u8, delta: i32) -> u8 {
    (current as i32 + delta * 5).clamp(10, 100) as u8
}

/// Parses a `vX.Y.Z` or `X.Y.Z[-pre]` tag into `(major, minor, patch)`.
pub fn parse_semver(tag: &str) -> Option<(u64, u64, u64)> {
    let trimmed = tag.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

/// Returns `true` when `latest_tag` represents a strictly newer semver than `current`.
pub fn is_newer_version(current: &str, latest_tag: &str) -> bool {
    match (parse_semver(current), parse_semver(latest_tag)) {
        (Some(cur), Some(lat)) => lat > cur,
        _ => false,
    }
}

/// Portable JSON backup containing only allowlisted Win-Lite config and theme files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuiteBackup {
    pub version: u32,
    pub suite_version: String,
    pub files: BTreeMap<String, String>,
}

impl SuiteBackup {
    pub fn export_from_root(local_appdata: &Path) -> Self {
        let mut files = BTreeMap::new();
        for &rel in BACKUP_ALLOWLIST {
            let full = local_appdata.join(rel);
            if let Ok(contents) = std::fs::read_to_string(&full) {
                files.insert(rel.to_string(), contents);
            }
        }
        Self {
            version: 1,
            suite_version: SUITE_VERSION.to_string(),
            files,
        }
    }

    pub fn import_to_root(&self, local_appdata: &Path) -> Result<usize, String> {
        let mut written = 0usize;
        for (rel, contents) in &self.files {
            let normalized = rel.replace('\\', "/");
            if !BACKUP_ALLOWLIST.contains(&normalized.as_str()) || normalized.contains("..") {
                continue;
            }
            let full = local_appdata.join(&normalized);
            if let Some(parent) = full.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed creating {}: {e}", parent.display()))?;
            }
            std::fs::write(&full, contents)
                .map_err(|e| format!("Failed writing {normalized}: {e}"))?;
            written += 1;
        }
        Ok(written)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_tab_parse_and_labels_work() {
        assert_eq!(SettingsTab::parse("appearance"), Some(SettingsTab::Appearance));
        assert_eq!(SettingsTab::parse("Search"), Some(SettingsTab::QuickSearch));
        assert_eq!(SettingsTab::parse("BAR"), Some(SettingsTab::Taskbar));
        assert_eq!(SettingsTab::parse("files"), Some(SettingsTab::Explorer));
        assert_eq!(SettingsTab::parse("ram"), Some(SettingsTab::System));
        assert_eq!(SettingsTab::parse("unknown"), None);
        assert_eq!(SettingsTab::ALL.len(), 5);
    }

    #[test]
    fn cycle_hotkey_wraps_cleanly() {
        assert_eq!(cycle_hotkey("Alt+Space"), "Ctrl+Space");
        assert_eq!(cycle_hotkey("Ctrl+Space"), "Win+Q");
        assert_eq!(cycle_hotkey("Win+Q"), "Alt+Space");
        assert_eq!(cycle_hotkey("Custom+K"), "Alt+Space");
    }

    #[test]
    fn taskbar_and_explorer_steppers_clamp_to_bounds() {
        assert_eq!(step_taskbar_height(36, -1), TASKBAR_HEIGHT_MIN);
        assert_eq!(step_taskbar_height(48, 1), 52);
        assert_eq!(step_taskbar_height(64, 1), TASKBAR_HEIGHT_MAX);
        assert_eq!(toggle_taskbar_position(TaskbarPosition::Bottom), TaskbarPosition::Top);
        assert_eq!(toggle_taskbar_alignment(AppAlignment::Center), AppAlignment::Left);
        assert!((clamp_explorer_zoom(step_explorer_zoom(1.0, 0.1)) - 1.1).abs() < 0.001);
        assert!((clamp_explorer_zoom(step_explorer_zoom(0.75, -0.5)) - MIN_ZOOM).abs() < 0.001);
        assert!((clamp_explorer_zoom(step_explorer_zoom(1.75, 0.5)) - MAX_ZOOM).abs() < 0.001);
        assert_eq!(step_quicksearch_depth(3, -1), 3);
        assert_eq!(step_quicksearch_depth(8, 2), 8);
        assert_eq!(step_quicksearch_results(8, -4), 8);
        assert_eq!(step_quicksearch_results(24, 4), 24);
    }

    #[test]
    fn reset_explorer_geometry_preserves_zoom_and_theme() {
        let mut s = SuiteSettings::default();
        s.explorer.left = 200;
        s.explorer.top = 150;
        s.explorer.maximized = true;
        s.explorer.zoom_scale = 1.25;
        s.explorer.theme = ThemePreset::TokyoNight;
        s.reset_explorer_geometry();
        assert_eq!(s.explorer.left, 0);
        assert_eq!(s.explorer.top, 0);
        assert_eq!(s.explorer.width, DEFAULT_WIDTH);
        assert_eq!(s.explorer.height, DEFAULT_HEIGHT);
        assert!(!s.explorer.maximized);
        assert!((s.explorer.zoom_scale - 1.25).abs() < 0.001);
        assert_eq!(s.explorer.theme, ThemePreset::TokyoNight);
    }

    #[test]
    fn custom_opacity_stepper_and_swatches_are_valid() {
        assert_eq!(step_custom_opacity(10, -1), 10);
        assert_eq!(step_custom_opacity(45, 1), 50);
        assert_eq!(step_custom_opacity(45, -1), 40);
        assert_eq!(step_custom_opacity(100, 1), 100);
        assert_eq!(CUSTOM_BASE_SWATCHES.len(), 10);
        assert_eq!(CUSTOM_ACCENT_SWATCHES.len(), 10);
    }

    #[test]
    fn tray_mode_cycles_and_labels_cleanly() {
        assert_eq!(cycle_tray_mode(TrayMode::Hybrid), TrayMode::NativeOverflow);
        assert_eq!(cycle_tray_mode(TrayMode::NativeOverflow), TrayMode::Server);
        assert_eq!(cycle_tray_mode(TrayMode::Server), TrayMode::Hybrid);

        assert_eq!(tray_mode_label(TrayMode::Hybrid), "Hybrid");
        assert_eq!(tray_mode_label(TrayMode::NativeOverflow), "Native Overflow");
        assert_eq!(tray_mode_label(TrayMode::Server), "Standalone Server");
    }

    #[test]
    fn semver_comparison_handles_tags_and_prereleases() {
        assert!(is_newer_version("0.4.3", "v0.4.4"));
        assert!(is_newer_version("0.4.3", "v0.5.0"));
        assert!(is_newer_version("0.4.3", "1.0.0"));
        assert!(!is_newer_version("0.4.4", "v0.4.4"));
        assert!(!is_newer_version("0.4.4", "v0.4.3"));
        assert!(!is_newer_version("0.4.4", "v0.4.4-rc1"));
        assert!(!is_newer_version("0.4.4", "invalid"));
    }

    #[test]
    fn suite_backup_roundtrips_and_enforces_allowlist() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let src = std::env::temp_dir().join(format!("wl_bk_src_{stamp}"));
        let dst = std::env::temp_dir().join(format!("wl_bk_dst_{stamp}"));

        std::fs::create_dir_all(src.join("quicksearch")).unwrap();
        std::fs::create_dir_all(src.join("rust-taskbar")).unwrap();
        std::fs::write(src.join("quicksearch/config.toml"), "hotkey = \"Alt+Space\"\n").unwrap();
        std::fs::write(src.join("rust-taskbar/config.toml"), "auto_hide = true\n").unwrap();
        std::fs::write(src.join("secret.txt"), "must not export").unwrap();

        let mut backup = SuiteBackup::export_from_root(&src);
        assert_eq!(backup.files.len(), 2);
        assert!(!backup.files.contains_key("secret.txt"));

        // Inject a malicious path; import must ignore it
        backup
            .files
            .insert("../escape.txt".to_string(), "nope".to_string());
        backup
            .files
            .insert("win-lite/evil.json".to_string(), "nope".to_string());

        let json = serde_json::to_string_pretty(&backup).unwrap();
        let decoded: SuiteBackup = serde_json::from_str(&json).unwrap();
        let count = decoded.import_to_root(&dst).unwrap();
        assert_eq!(count, 2);
        assert_eq!(
            std::fs::read_to_string(dst.join("quicksearch/config.toml")).unwrap(),
            "hotkey = \"Alt+Space\"\n"
        );
        assert!(!dst.join("win-lite/evil.json").exists());
        assert!(!dst.parent().unwrap().join("escape.txt").exists());

        let _ = std::fs::remove_dir_all(&src);
        let _ = std::fs::remove_dir_all(&dst);
    }
}
