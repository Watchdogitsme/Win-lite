//! Standalone native Win32 + software Direct2D Settings UI for Win-Lite.

use crate::sys::{
    clear_quicksearch_cache, is_run_entry_enabled, is_rust_explorer_default, launch_sibling_exe,
    open_path, pick_backup_open_path, pick_backup_save_path, query_suite_ram, quit_quicksearch,
    reset_explorer_quick_access, restart_sibling_exe, set_run_entry, set_rust_explorer_default,
    shell_open, spawn_update_check, AppRamRow, UpdateCheckResult, WM_APP_UPDATE_CHECK,
};
use parking_lot::Mutex;
use rust_taskbar::config::{AppAlignment, TaskbarPosition};
use std::cell::RefCell;
use std::mem::zeroed;
use std::sync::atomic::{AtomicU32, Ordering};
use win_lite_core::d2d::{Align, ColorF, D2dRenderer, FontKind, RectF};
use win_lite_core::i18n::{
    available_settings, broadcast_language_changed, init_language, reload_language,
    set_active_language, setting_display_label, tr, WINLITE_LANG_BROADCAST_MSG,
};
use win_lite_core::popup_menu::{show_popup_menu, MenuAlign, MenuItem};
use win_lite_core::theme::{
    is_theme_setting_change, parse_colorization_argb, reload_custom_theme, save_custom_theme,
    save_shared_theme_preset, win as theme_win, BackdropKind, CustomThemeConfig, RgbColor,
    ThemeMode, ThemePreset, WINLITE_THEME_BROADCAST_MSG,
};
use win_lite_core::win_util::{
    apply_acrylic_glass, dpi_scale, px, pxf, query_memory_status, to_wide, trim_working_set,
};
use win_lite_settings::palette::SettingsPalette;
use win_lite_settings::state::{
    clamp_explorer_zoom, cycle_hotkey, cycle_tray_mode, is_newer_version, step_custom_opacity,
    step_explorer_zoom, step_quicksearch_depth, step_quicksearch_results, step_taskbar_height,
    toggle_taskbar_alignment, toggle_taskbar_position, tray_mode_label, SettingsTab, SuiteBackup,
    SuiteSettings, CUSTOM_ACCENT_SWATCHES, CUSTOM_BASE_SWATCHES, RELEASES_PAGE_URL, SUITE_VERSION,
};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, EndPaint, InvalidateRect, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClientRect, GetMessageW, LoadCursorW,
    LoadIconW, LoadImageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SendMessageW,
    ShowWindow, TranslateMessage, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, HICON, ICON_BIG,
    ICON_SMALL, IDC_ARROW, IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTCOLOR, MINMAXINFO, MSG,
    SIZE_MINIMIZED, SW_SHOW, WM_DESTROY, WM_DPICHANGED, WM_DWMCOLORIZATIONCOLORCHANGED,
    WM_ERASEBKGND, WM_GETMINMAXINFO, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT,
    WM_SETICON, WM_SETTINGCHANGE, WM_SIZE, WNDCLASSW, WS_OVERLAPPEDWINDOW,
};

pub const WINDOW_CLASS_NAME: &str = "WinLiteSettingsClass";
const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_THEMECHANGED: u32 = 0x031A;

const DEFAULT_W: i32 = 940;
const DEFAULT_H: i32 = 660;
const MIN_W: i32 = 760;
const MIN_H: i32 = 520;
const SIDEBAR_W: f32 = 204.0;

static WINLITE_THEME_MSG: AtomicU32 = AtomicU32::new(0);
static WINLITE_LANG_MSG: AtomicU32 = AtomicU32::new(0);
static STATE: Mutex<Option<AppState>> = Mutex::new(None);

thread_local! {
    static D2D: RefCell<Option<D2dRenderer>> = const { RefCell::new(None) };
    static TRACK_LEAVE: RefCell<bool> = const { RefCell::new(false) };
}

#[derive(Clone, Debug)]
enum Action {
    SelectTab(SettingsTab),
    SelectTheme(ThemePreset),
    OpenLanguageMenu(RECT),
    ResetDefaultTheme,

    // Custom Theme Creator
    SetCustomBase(u32, bool),
    SetCustomAccent(u32),
    SetCustomBackdrop(BackdropKind),
    StepCustomOpacity(i32),
    ToggleCustomSystemAccent,
    ToggleCustomLightMode,
    ToggleCustomSquircles,
    ApplyCustomTheme,
    ResetCustomTheme,

    // QuickSearch
    CycleQsHotkey,
    ToggleQsWinKey,
    ToggleQsWinS,
    ToggleQsWinE,
    ToggleQsFreeze,
    ToggleQsUsn,
    ToggleQsWeb,
    ToggleQsTray,
    ToggleQsPersist,
    StepQsDepth(i32),
    StepQsResults(i32),
    RebuildQsIndex,
    QuitQs,
    OpenQsConfig,
    RestartQs,

    // Taskbar
    ToggleTbPosition,
    ToggleTbAlignment,
    StepTbHeight(i32),
    ToggleTbTaskView,
    ToggleTbChevron,
    CycleTbTrayMode,
    ToggleTbPromotedTray,
    ToggleTbKeyboard,
    ToggleTb24h,
    ToggleTbSeconds,
    ToggleTbOsd,
    ToggleTbSmoothAnim,
    ToggleTbTooltips,
    ToggleTbHideNative,
    ToggleTbAutoHide,
    ToggleTbAutoHideFs,
    ToggleTbMultiMon,
    ToggleTbFreezeWidgets,
    ToggleTbFreezeShellExp,
    ToggleTbReplaceTaskView,
    ToggleTbReplaceAltTab,
    OpenTbConfig,
    RestartTb,
    RestoreNativeTb,

    // Explorer
    ToggleExplorerDefault,
    StepExplorerZoom(i32), // -10 / +10 -> -0.1 / +0.1
    ResetExplorerQuickAccess,
    ResetExplorerGeometry,
    OpenExplorer,
    OpenExplorerDir,

    // System
    RefreshRam,
    ToggleStartupQs,
    ToggleStartupTb,
    LaunchQs,
    LaunchTb,
    LaunchExplorer,
    OpenDataDir,
    CheckUpdates,
    OpenUpdateRelease,
    ExportBackup,
    ImportBackup,
}

#[derive(Clone)]
struct HitRect {
    rect: RECT,
    action: Action,
}

struct AppState {
    tab: SettingsTab,
    settings: SuiteSettings,
    theme_mode: ThemeMode,
    palette: SettingsPalette,
    scroll_y: f32,
    content_h: f32,
    view_h: f32,
    hover_idx: Option<usize>,
    hitboxes: Vec<HitRect>,
    ram_rows: Vec<AppRamRow>,
    startup_qs: bool,
    startup_tb: bool,
    explorer_default: bool,
    update_checking: bool,
    update_result: Option<(String, String, bool)>,
    status_note: String,
}

fn read_palette(preset: ThemePreset, explicit_argb: Option<u32>) -> (ThemeMode, SettingsPalette) {
    let sys_mode = theme_win::read_system_theme_mode();
    let accent = match explicit_argb {
        Some(argb) => parse_colorization_argb(argb),
        None => theme_win::read_dwm_accent_color(),
    };
    let eff = preset.effective_mode(sys_mode);
    (eff, SettingsPalette::from_preset(preset, sys_mode, accent))
}

unsafe fn sync_window_theme(hwnd: HWND, explicit_argb: Option<u32>) {
    let preset = STATE
        .lock()
        .as_ref()
        .map(|s| s.settings.theme)
        .unwrap_or_default();
    let (eff, palette) = read_palette(preset, explicit_argb);
    theme_win::apply_native_menu_theme(eff);
    apply_acrylic_glass(
        hwnd,
        eff,
        preset.backdrop(),
        preset.dwm_border_colorref(eff),
    );
    if let Some(s) = STATE.lock().as_mut() {
        s.theme_mode = eff;
        s.palette = palette;
    }
    let _ = InvalidateRect(hwnd, None, false);
}

fn load_embedded_app_icon(size: i32) -> HICON {
    unsafe {
        let hinst = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
        if let Ok(h) = LoadImageW(
            hinst,
            PCWSTR(1 as *const u16),
            IMAGE_ICON,
            size,
            size,
            LR_DEFAULTCOLOR,
        ) {
            if !h.0.is_null() {
                return HICON(h.0);
            }
        }
        LoadIconW(None, IDI_APPLICATION).unwrap_or_default()
    }
}

pub fn run(initial_tab: SettingsTab) -> Result<(), String> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    init_language();
    let settings = SuiteSettings::load();
    let (theme_mode, palette) = read_palette(settings.theme, None);
    theme_win::apply_native_menu_theme(theme_mode);

    let ram_rows = query_suite_ram();
    let startup_qs = is_run_entry_enabled("QuickSearch");
    let startup_tb = is_run_entry_enabled("RustTaskbar");
    let explorer_default = is_rust_explorer_default();

    *STATE.lock() = Some(AppState {
        tab: initial_tab,
        settings,
        theme_mode,
        palette,
        scroll_y: 0.0,
        content_h: 0.0,
        view_h: 560.0,
        hover_idx: None,
        hitboxes: Vec::new(),
        ram_rows,
        startup_qs,
        startup_tb,
        explorer_default,
        update_checking: false,
        update_result: None,
        status_note: String::new(),
    });

    unsafe {
        let hinst = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
        let cls_w = to_wide(WINDOW_CLASS_NAME);
        let title_w = to_wide("Win-Lite Settings");
        let big_icon = load_embedded_app_icon(32);
        let small_icon = load_embedded_app_icon(16);
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: big_icon,
            lpszClassName: PCWSTR(cls_w.as_ptr()),
            ..zeroed()
        };
        if RegisterClassW(&wc) == 0 {
            return Err("RegisterClassW failed".to_string());
        }

        let hwnd = CreateWindowExW(
            Default::default(),
            PCWSTR(cls_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            DEFAULT_W,
            DEFAULT_H,
            None,
            None,
            hinst,
            None,
        )
        .map_err(|e| format!("CreateWindowExW failed: {e}"))?;

        let tm_w = to_wide(WINLITE_THEME_BROADCAST_MSG);
        WINLITE_THEME_MSG.store(RegisterWindowMessageW(PCWSTR(tm_w.as_ptr())), Ordering::Relaxed);
        let lm_w = to_wide(WINLITE_LANG_BROADCAST_MSG);
        WINLITE_LANG_MSG.store(RegisterWindowMessageW(PCWSTR(lm_w.as_ptr())), Ordering::Relaxed);

        let _ = SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_BIG as usize), LPARAM(big_icon.0 as isize));
        let _ = SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_SMALL as usize), LPARAM(small_icon.0 as isize));

        let preset = STATE
            .lock()
            .as_ref()
            .map(|s| s.settings.theme)
            .unwrap_or_default();
        apply_acrylic_glass(
            hwnd,
            theme_mode,
            preset.backdrop(),
            preset.dwm_border_colorref(theme_mode),
        );

        D2D.with(|cell| {
            *cell.borrow_mut() = D2dRenderer::new(hwnd).ok();
        });

        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = InvalidateRect(hwnd, None, false);

        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    D2D.with(|cell| {
        *cell.borrow_mut() = None;
    });
    win_lite_core::d2d::shutdown_shared_factories();
    Ok(())
}

fn hit_test(hitboxes: &[HitRect], x: i32, y: i32) -> Option<usize> {
    for (i, h) in hitboxes.iter().enumerate().rev() {
        if x >= h.rect.left && x < h.rect.right && y >= h.rect.top && y < h.rect.bottom {
            return Some(i);
        }
    }
    None
}

unsafe fn execute_action(hwnd: HWND, action: Action) {
    let mut save_qs = false;
    let mut save_tb = false;
    let mut save_ex = false;
    let mut save_custom_cfg: Option<CustomThemeConfig> = None;
    let mut theme_change: Option<ThemePreset> = None;
    let mut open_lang_menu: Option<RECT> = None;

    {
        let mut guard = STATE.lock();
        let Some(s) = guard.as_mut() else {
            return;
        };
        match action {
            Action::SelectTab(tab) => {
                if s.tab != tab {
                    s.tab = tab;
                    s.scroll_y = 0.0;
                    s.hover_idx = None;
                    s.status_note.clear();
                }
            }
            Action::SelectTheme(preset) => {
                s.settings.theme = preset;
                s.settings.explorer.theme = preset;
                save_ex = true;
                theme_change = Some(preset);
                s.status_note = format!("Applied theme: {}", preset.meta().name);
            }
            Action::OpenLanguageMenu(pill_rc) => {
                open_lang_menu = Some(pill_rc);
            }
            Action::ResetDefaultTheme => {
                let def_custom = CustomThemeConfig::default();
                s.settings.custom_theme = def_custom;
                save_custom_cfg = Some(def_custom);
                s.settings.theme = ThemePreset::Default;
                s.settings.explorer.theme = ThemePreset::Default;
                save_ex = true;
                theme_change = Some(ThemePreset::Default);
                s.status_note = tr("settings.reset_theme_done", "Reset to Default Windows theme");
            }
            Action::SetCustomBase(hex, is_light) => {
                s.settings.custom_theme.base_hex = hex;
                s.settings.custom_theme.light_mode = is_light;
                s.settings.custom_theme.panel_hex =
                    CustomThemeConfig::derive_panel_hex(hex, is_light);
                save_custom_cfg = Some(s.settings.custom_theme);
                s.settings.theme = ThemePreset::Custom;
                s.settings.explorer.theme = ThemePreset::Custom;
                save_ex = true;
                theme_change = Some(ThemePreset::Custom);
                s.status_note = format!("Custom base set to #{:06X}", hex);
            }
            Action::SetCustomAccent(hex) => {
                s.settings.custom_theme.accent_hex = hex;
                s.settings.custom_theme.use_system_accent = false;
                save_custom_cfg = Some(s.settings.custom_theme);
                s.settings.theme = ThemePreset::Custom;
                s.settings.explorer.theme = ThemePreset::Custom;
                save_ex = true;
                theme_change = Some(ThemePreset::Custom);
                s.status_note = format!("Custom accent set to #{:06X}", hex);
            }
            Action::SetCustomBackdrop(backdrop) => {
                s.settings.custom_theme.backdrop = backdrop;
                save_custom_cfg = Some(s.settings.custom_theme);
                s.settings.theme = ThemePreset::Custom;
                s.settings.explorer.theme = ThemePreset::Custom;
                save_ex = true;
                theme_change = Some(ThemePreset::Custom);
                s.status_note = format!("Custom backdrop: {}", backdrop.label());
            }
            Action::StepCustomOpacity(delta) => {
                let next = step_custom_opacity(s.settings.custom_theme.opacity_pct, delta);
                s.settings.custom_theme.opacity_pct = next;
                save_custom_cfg = Some(s.settings.custom_theme);
                s.settings.theme = ThemePreset::Custom;
                s.settings.explorer.theme = ThemePreset::Custom;
                save_ex = true;
                theme_change = Some(ThemePreset::Custom);
                s.status_note = if s.settings.custom_theme.backdrop == BackdropKind::None {
                    "Opaque backdrop forces 100% opacity".to_string()
                } else {
                    format!("Custom opacity set to {next}%")
                };
            }
            Action::ToggleCustomSystemAccent => {
                s.settings.custom_theme.use_system_accent =
                    !s.settings.custom_theme.use_system_accent;
                save_custom_cfg = Some(s.settings.custom_theme);
                s.settings.theme = ThemePreset::Custom;
                s.settings.explorer.theme = ThemePreset::Custom;
                save_ex = true;
                theme_change = Some(ThemePreset::Custom);
                s.status_note = if s.settings.custom_theme.use_system_accent {
                    "Custom theme synced to Windows system accent".to_string()
                } else {
                    "Custom theme using selected accent swatch".to_string()
                };
            }
            Action::ToggleCustomLightMode => {
                let next = !s.settings.custom_theme.light_mode;
                s.settings.custom_theme.light_mode = next;
                s.settings.custom_theme.panel_hex =
                    CustomThemeConfig::derive_panel_hex(s.settings.custom_theme.base_hex, next);
                save_custom_cfg = Some(s.settings.custom_theme);
                s.settings.theme = ThemePreset::Custom;
                s.settings.explorer.theme = ThemePreset::Custom;
                save_ex = true;
                theme_change = Some(ThemePreset::Custom);
                s.status_note = if next {
                    "Custom theme switched to Light ink mode".to_string()
                } else {
                    "Custom theme switched to Dark ink mode".to_string()
                };
            }
            Action::ToggleCustomSquircles => {
                s.settings.custom_theme.use_squircles = !s.settings.custom_theme.use_squircles;
                save_custom_cfg = Some(s.settings.custom_theme);
                s.settings.theme = ThemePreset::Custom;
                s.settings.explorer.theme = ThemePreset::Custom;
                save_ex = true;
                theme_change = Some(ThemePreset::Custom);
            }
            Action::ApplyCustomTheme => {
                save_custom_cfg = Some(s.settings.custom_theme);
                s.settings.theme = ThemePreset::Custom;
                s.settings.explorer.theme = ThemePreset::Custom;
                save_ex = true;
                theme_change = Some(ThemePreset::Custom);
                s.status_note = "Applied Custom Theme across Win-Lite".to_string();
            }
            Action::ResetCustomTheme => {
                let def = CustomThemeConfig::default();
                s.settings.custom_theme = def;
                save_custom_cfg = Some(def);
                s.settings.theme = ThemePreset::Custom;
                s.settings.explorer.theme = ThemePreset::Custom;
                save_ex = true;
                theme_change = Some(ThemePreset::Custom);
                s.status_note = "Reset Custom Theme to defaults".to_string();
            }
            Action::CycleQsHotkey => {
                s.settings.quicksearch.hotkey = cycle_hotkey(&s.settings.quicksearch.hotkey);
                save_qs = true;
                s.status_note = format!("Hotkey set to {} (applied live)", s.settings.quicksearch.hotkey);
            }
            Action::ToggleQsWinKey => {
                s.settings.quicksearch.intercept_win_key = !s.settings.quicksearch.intercept_win_key;
                save_qs = true;
            }
            Action::ToggleQsWinS => {
                s.settings.quicksearch.intercept_win_s = !s.settings.quicksearch.intercept_win_s;
                save_qs = true;
            }
            Action::ToggleQsWinE => {
                s.settings.quicksearch.intercept_win_e = !s.settings.quicksearch.intercept_win_e;
                save_qs = true;
            }
            Action::ToggleQsFreeze => {
                s.settings.quicksearch.freeze_windows_search = !s.settings.quicksearch.freeze_windows_search;
                save_qs = true;
            }
            Action::ToggleQsUsn => {
                s.settings.quicksearch.use_usn_journal = !s.settings.quicksearch.use_usn_journal;
                save_qs = true;
            }
            Action::ToggleQsWeb => {
                s.settings.quicksearch.enable_web_fallback = !s.settings.quicksearch.enable_web_fallback;
                save_qs = true;
            }
            Action::ToggleQsTray => {
                s.settings.quicksearch.show_tray_icon = !s.settings.quicksearch.show_tray_icon;
                save_qs = true;
            }
            Action::ToggleQsPersist => {
                s.settings.quicksearch.persist_settings = !s.settings.quicksearch.persist_settings;
                save_qs = true;
            }
            Action::StepQsDepth(d) => {
                s.settings.quicksearch.max_depth =
                    step_quicksearch_depth(s.settings.quicksearch.max_depth, d);
                save_qs = true;
            }
            Action::StepQsResults(d) => {
                s.settings.quicksearch.max_results =
                    step_quicksearch_results(s.settings.quicksearch.max_results, d);
                save_qs = true;
            }
            Action::ToggleTbPosition => {
                s.settings.taskbar.position = toggle_taskbar_position(s.settings.taskbar.position);
                save_tb = true;
                s.status_note = "Taskbar position updated".to_string();
            }
            Action::ToggleTbAlignment => {
                s.settings.taskbar.alignment = toggle_taskbar_alignment(s.settings.taskbar.alignment);
                save_tb = true;
            }
            Action::StepTbHeight(d) => {
                s.settings.taskbar.height_px = step_taskbar_height(s.settings.taskbar.height_px, d);
                save_tb = true;
            }
            Action::ToggleTbTaskView => {
                s.settings.taskbar.show_task_view = !s.settings.taskbar.show_task_view;
                save_tb = true;
            }
            Action::ToggleTbChevron => {
                s.settings.taskbar.show_tray_chevron = !s.settings.taskbar.show_tray_chevron;
                save_tb = true;
            }
            Action::CycleTbTrayMode => {
                let next = cycle_tray_mode(s.settings.taskbar.tray_mode);
                s.settings.taskbar.tray_mode = next;
                save_tb = true;
                s.status_note = format!("System tray mode set to {}", tray_mode_label(next));
            }
            Action::ToggleTbPromotedTray => {
                s.settings.taskbar.show_promoted_tray_icons =
                    !s.settings.taskbar.show_promoted_tray_icons;
                save_tb = true;
            }
            Action::ToggleTbKeyboard => {
                s.settings.taskbar.show_keyboard_layout = !s.settings.taskbar.show_keyboard_layout;
                save_tb = true;
            }
            Action::ToggleTb24h => {
                s.settings.taskbar.use_24h_clock = !s.settings.taskbar.use_24h_clock;
                save_tb = true;
            }
            Action::ToggleTbSeconds => {
                s.settings.taskbar.show_clock_seconds = !s.settings.taskbar.show_clock_seconds;
                save_tb = true;
            }
            Action::ToggleTbOsd => {
                s.settings.taskbar.enable_osd = !s.settings.taskbar.enable_osd;
                save_tb = true;
            }
            Action::ToggleTbSmoothAnim => {
                s.settings.taskbar.smooth_animations = !s.settings.taskbar.smooth_animations;
                save_tb = true;
            }
            Action::ToggleTbTooltips => {
                s.settings.taskbar.show_tooltips = !s.settings.taskbar.show_tooltips;
                save_tb = true;
            }
            Action::ToggleTbHideNative => {
                s.settings.taskbar.hide_native_taskbar = !s.settings.taskbar.hide_native_taskbar;
                save_tb = true;
            }
            Action::ToggleTbAutoHide => {
                s.settings.taskbar.auto_hide = !s.settings.taskbar.auto_hide;
                save_tb = true;
            }
            Action::ToggleTbAutoHideFs => {
                s.settings.taskbar.auto_hide_on_fullscreen = !s.settings.taskbar.auto_hide_on_fullscreen;
                save_tb = true;
            }
            Action::ToggleTbMultiMon => {
                s.settings.taskbar.multi_monitor = !s.settings.taskbar.multi_monitor;
                save_tb = true;
            }
            Action::ToggleTbFreezeWidgets => {
                s.settings.taskbar.freeze_widgets = !s.settings.taskbar.freeze_widgets;
                save_tb = true;
            }
            Action::ToggleTbFreezeShellExp => {
                s.settings.taskbar.freeze_shell_experience_host = !s.settings.taskbar.freeze_shell_experience_host;
                save_tb = true;
            }
            Action::ToggleTbReplaceTaskView => {
                s.settings.taskbar.replace_task_view = !s.settings.taskbar.replace_task_view;
                save_tb = true;
            }
            Action::ToggleTbReplaceAltTab => {
                s.settings.taskbar.replace_alt_tab = !s.settings.taskbar.replace_alt_tab;
                save_tb = true;
            }
            Action::StepExplorerZoom(pct) => {
                let next = clamp_explorer_zoom(step_explorer_zoom(
                    s.settings.explorer.zoom_scale,
                    pct as f32 / 100.0,
                ));
                s.settings.explorer.zoom_scale = next;
                save_ex = true;
                s.status_note = format!("Explorer default zoom set to {:.0}%", next * 100.0);
            }
            Action::ResetExplorerQuickAccess => {
                drop(guard);
                let ok = reset_explorer_quick_access();
                theme_win::broadcast_config_changed();
                if let Some(st) = STATE.lock().as_mut() {
                    st.status_note = if ok {
                        "Explorer Quick Access reset to default folders".to_string()
                    } else {
                        "Could not reset Quick Access".to_string()
                    };
                }
                let _ = InvalidateRect(hwnd, None, false);
                return;
            }
            Action::ResetExplorerGeometry => {
                s.settings.reset_explorer_geometry();
                save_ex = true;
                s.status_note = "Explorer window geometry reset to defaults".to_string();
            }
            Action::RebuildQsIndex => {
                drop(guard);
                let ok = clear_quicksearch_cache();
                restart_sibling_exe(hwnd, "quicksearch.exe");
                let note = if ok {
                    "Cleared cache & rebuilding QuickSearch index...".to_string()
                } else {
                    "Could not remove index_cache.json; restarting QuickSearch...".to_string()
                };
                if let Some(st) = STATE.lock().as_mut() {
                    st.status_note = note;
                }
                let _ = InvalidateRect(hwnd, None, false);
                return;
            }
            Action::QuitQs => {
                drop(guard);
                let stopped = quit_quicksearch();
                if let Some(st) = STATE.lock().as_mut() {
                    st.status_note = if stopped {
                        "Closed QuickSearch (Windows Search restored)".to_string()
                    } else {
                        "QuickSearch is not running".to_string()
                    };
                }
                let _ = InvalidateRect(hwnd, None, false);
                return;
            }
            Action::OpenQsConfig => {
                drop(guard);
                open_path(hwnd, &quicksearch::config::Config::config_path());
                return;
            }
            Action::RestartQs => {
                drop(guard);
                restart_sibling_exe(hwnd, "quicksearch.exe");
                if let Some(st) = STATE.lock().as_mut() {
                    st.status_note = "Restarting quicksearch.exe...".to_string();
                }
                let _ = InvalidateRect(hwnd, None, false);
                return;
            }
            Action::OpenTbConfig => {
                drop(guard);
                open_path(hwnd, &rust_taskbar::config::Config::config_path());
                return;
            }
            Action::RestartTb => {
                drop(guard);
                restart_sibling_exe(hwnd, "rust-taskbar.exe");
                if let Some(st) = STATE.lock().as_mut() {
                    st.status_note = "Restarting rust-taskbar.exe...".to_string();
                }
                let _ = InvalidateRect(hwnd, None, false);
                return;
            }
            Action::RestoreNativeTb => {
                drop(guard);
                launch_sibling_exe(hwnd, "rust-taskbar.exe", Some("--restore-native"));
                if let Some(st) = STATE.lock().as_mut() {
                    st.status_note = "Requested native Windows taskbar restore".to_string();
                }
                let _ = InvalidateRect(hwnd, None, false);
                return;
            }
            Action::ToggleExplorerDefault => {
                let next = !s.explorer_default;
                drop(guard);
                let res = set_rust_explorer_default(next);
                let mut qs_to_save = None;
                if let Some(st) = STATE.lock().as_mut() {
                    match res {
                        Ok(()) => {
                            st.explorer_default = next;
                            st.settings.quicksearch.intercept_win_e = next;
                            qs_to_save = Some(st.settings.clone());
                            st.status_note = if next {
                                "Rust Explorer set as default File Explorer".to_string()
                            } else {
                                "Disabled Rust Explorer (restored Windows / custom explorer)"
                                    .to_string()
                            };
                        }
                        Err(e) => {
                            st.status_note = e;
                        }
                    }
                }
                if let Some(cfg) = qs_to_save {
                    cfg.save_quicksearch();
                    theme_win::broadcast_config_changed();
                }
                let _ = InvalidateRect(hwnd, None, false);
                return;
            }
            Action::OpenExplorer | Action::LaunchExplorer => {
                drop(guard);
                launch_sibling_exe(hwnd, "rust-explorer.exe", None);
                return;
            }
            Action::OpenExplorerDir => {
                drop(guard);
                if let Some(dir) = rust_explorer::window_state::window_state_path()
                    .and_then(|p| p.parent().map(|d| d.to_path_buf()))
                {
                    open_path(hwnd, &dir);
                }
                return;
            }
            Action::RefreshRam => {
                drop(guard);
                let rows = query_suite_ram();
                if let Some(st) = STATE.lock().as_mut() {
                    st.ram_rows = rows;
                    st.status_note = "Refreshed suite memory snapshot".to_string();
                }
                let _ = InvalidateRect(hwnd, None, false);
                return;
            }
            Action::ToggleStartupQs => {
                let next = !s.startup_qs;
                drop(guard);
                let res = set_run_entry("QuickSearch", "quicksearch.exe", next);
                if let Some(st) = STATE.lock().as_mut() {
                    if res.is_ok() {
                        st.startup_qs = next;
                        st.status_note = if next {
                            "Enabled QuickSearch at Windows login (HKCU)".to_string()
                        } else {
                            "Disabled QuickSearch at Windows login (HKCU)".to_string()
                        };
                    } else if let Err(e) = res {
                        st.status_note = e;
                    }
                }
                let _ = InvalidateRect(hwnd, None, false);
                return;
            }
            Action::ToggleStartupTb => {
                let next = !s.startup_tb;
                drop(guard);
                let res = set_run_entry("RustTaskbar", "rust-taskbar.exe", next);
                if let Some(st) = STATE.lock().as_mut() {
                    if res.is_ok() {
                        st.startup_tb = next;
                        st.status_note = if next {
                            "Enabled Rust Taskbar at Windows login (HKCU)".to_string()
                        } else {
                            "Disabled Rust Taskbar at Windows login (HKCU)".to_string()
                        };
                    } else if let Err(e) = res {
                        st.status_note = e;
                    }
                }
                let _ = InvalidateRect(hwnd, None, false);
                return;
            }
            Action::LaunchQs => {
                drop(guard);
                launch_sibling_exe(hwnd, "quicksearch.exe", None);
                return;
            }
            Action::LaunchTb => {
                drop(guard);
                launch_sibling_exe(hwnd, "rust-taskbar.exe", None);
                return;
            }
            Action::OpenDataDir => {
                drop(guard);
                if let Some(dir) = std::env::var_os("LOCALAPPDATA") {
                    open_path(hwnd, &std::path::PathBuf::from(dir).join("WinLite"));
                }
                return;
            }
            Action::CheckUpdates => {
                if s.update_checking {
                    return;
                }
                s.update_checking = true;
                s.status_note = "Checking GitHub Releases for updates...".to_string();
                drop(guard);
                spawn_update_check(hwnd);
                let _ = InvalidateRect(hwnd, None, false);
                return;
            }
            Action::OpenUpdateRelease => {
                let url = s
                    .update_result
                    .as_ref()
                    .map(|(_, u, _)| u.clone())
                    .unwrap_or_else(|| RELEASES_PAGE_URL.to_string());
                drop(guard);
                shell_open(hwnd, &url, None);
                return;
            }
            Action::ExportBackup => {
                drop(guard);
                let Some(dest) = pick_backup_save_path(hwnd) else {
                    return;
                };
                let Some(local_appdata) = std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from) else {
                    if let Some(st) = STATE.lock().as_mut() {
                        st.status_note = "LOCALAPPDATA is not set".to_string();
                    }
                    let _ = InvalidateRect(hwnd, None, false);
                    return;
                };
                let backup = SuiteBackup::export_from_root(&local_appdata);
                let note = match serde_json::to_string_pretty(&backup)
                    .map_err(|e| e.to_string())
                    .and_then(|json| std::fs::write(&dest, json).map_err(|e| e.to_string()))
                {
                    Ok(()) => format!(
                        "Exported {} settings files to {}",
                        backup.files.len(),
                        dest.file_name().and_then(|n| n.to_str()).unwrap_or("backup.json")
                    ),
                    Err(e) => format!("Backup export failed: {e}"),
                };
                if let Some(st) = STATE.lock().as_mut() {
                    st.status_note = note;
                }
                let _ = InvalidateRect(hwnd, None, false);
                return;
            }
            Action::ImportBackup => {
                drop(guard);
                let Some(src) = pick_backup_open_path(hwnd) else {
                    return;
                };
                let Some(local_appdata) = std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from) else {
                    if let Some(st) = STATE.lock().as_mut() {
                        st.status_note = "LOCALAPPDATA is not set".to_string();
                    }
                    let _ = InvalidateRect(hwnd, None, false);
                    return;
                };
                let imported = std::fs::read_to_string(&src)
                    .map_err(|e| e.to_string())
                    .and_then(|raw| serde_json::from_str::<SuiteBackup>(&raw).map_err(|e| e.to_string()))
                    .and_then(|bk| bk.import_to_root(&local_appdata));
                match imported {
                    Ok(count) => {
                        let reloaded = SuiteSettings::load();
                        if let Some(st) = STATE.lock().as_mut() {
                            st.settings = reloaded;
                            st.status_note = format!("Restored {count} settings files — synced live");
                        }
                        sync_window_theme(hwnd, None);
                        theme_win::broadcast_theme_changed();
                        theme_win::broadcast_config_changed();
                    }
                    Err(e) => {
                        if let Some(st) = STATE.lock().as_mut() {
                            st.status_note = format!("Backup import failed: {e}");
                        }
                    }
                }
                let _ = InvalidateRect(hwnd, None, false);
                return;
            }
        }
    }

    // Perform disk saves, popup menus, and OS broadcasts OUTSIDE `STATE.lock()`.
    if let Some(pill_rc) = open_lang_menu {
        let (current_lang, preset) = {
            let g = STATE.lock();
            match g.as_ref() {
                Some(s) => (s.settings.language.clone(), s.settings.theme),
                None => return,
            }
        };
        let langs = available_settings();
        let mut items: Vec<MenuItem> = Vec::with_capacity(langs.len() + 1);
        for (idx, lang) in langs.iter().enumerate() {
            if idx == 1 {
                items.push(MenuItem::separator());
            }
            items.push(
                MenuItem::action(idx, setting_display_label(lang))
                    .with_checked(*lang == current_lang),
            );
        }
        let mut pt = POINT {
            x: pill_rc.right,
            y: pill_rc.bottom + 4,
        };
        let _ = ClientToScreen(hwnd, &mut pt);
        let sys_mode = theme_win::read_system_theme_mode();
        let accent = theme_win::read_dwm_accent_color();
        if let Some(chosen_idx) =
            show_popup_menu(hwnd, pt, MenuAlign::TopRight, preset, sys_mode, accent, &items)
        {
            if let Some(chosen) = langs.get(chosen_idx) {
                if let Some(s) = STATE.lock().as_mut() {
                    s.settings.save_language(chosen.clone());
                    set_active_language(chosen.clone());
                    s.status_note = format!(
                        "{}: {}",
                        tr("settings.language_title", "Display Language"),
                        setting_display_label(chosen)
                    );
                }
                broadcast_language_changed();
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
        return;
    }
    if let Some(custom_cfg) = save_custom_cfg {
        save_custom_theme(&custom_cfg);
    }
    if let Some(preset) = theme_change {
        save_shared_theme_preset(preset);
        if save_ex {
            if let Some(cfg) = STATE.lock().as_ref().map(|s| s.settings.clone()) {
                cfg.save_explorer();
            }
        }
        sync_window_theme(hwnd, None);
        theme_win::broadcast_theme_changed();
        return;
    }
    if save_qs || save_tb || save_ex {
        let snapshot = STATE.lock().as_ref().map(|s| s.settings.clone());
        if let Some(cfg) = snapshot {
            if save_qs {
                cfg.save_quicksearch();
            }
            if save_tb {
                cfg.save_taskbar();
            }
            if save_ex {
                cfg.save_explorer();
            }
        }
        theme_win::broadcast_config_changed();
    }
    let _ = InvalidateRect(hwnd, None, false);
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_GETMINMAXINFO => {
            let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
            let scale = dpi_scale(hwnd);
            mmi.ptMinTrackSize.x = px(MIN_W, scale);
            mmi.ptMinTrackSize.y = px(MIN_H, scale);
            LRESULT(0)
        }
        WM_SIZE => {
            let kind = wparam.0 as u32;
            if kind == SIZE_MINIMIZED {
                D2D.with(|c| {
                    if let Some(r) = c.borrow_mut().as_mut() {
                        r.release_target();
                    }
                });
                trim_working_set();
            } else {
                let w = (lparam.0 & 0xFFFF) as u32;
                let h = ((lparam.0 >> 16) & 0xFFFF) as u32;
                if w > 0 && h > 0 {
                    D2D.with(|c| {
                        if let Some(r) = c.borrow_mut().as_mut() {
                            let _ = r.resize(w, h);
                        }
                    });
                }
            }
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_DPICHANGED => {
            sync_window_theme(hwnd, None);
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            let ptr = lparam.0 as *const u16;
            let section = if !ptr.is_null() {
                let mut len = 0usize;
                while *ptr.add(len) != 0 && len < 64 {
                    len += 1;
                }
                Some(String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len)))
            } else {
                None
            };
            if is_theme_setting_change(section.as_deref()) {
                sync_window_theme(hwnd, None);
            }
            LRESULT(0)
        }
        WM_DWMCOLORIZATIONCOLORCHANGED => {
            sync_window_theme(hwnd, Some(wparam.0 as u32));
            LRESULT(0)
        }
        WM_THEMECHANGED => {
            sync_window_theme(hwnd, None);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            TRACK_LEAVE.with(|t| {
                if !*t.borrow() {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                    *t.borrow_mut() = true;
                }
            });
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let changed = {
                let mut g = STATE.lock();
                if let Some(s) = g.as_mut() {
                    let h = hit_test(&s.hitboxes, x, y);
                    if h != s.hover_idx {
                        s.hover_idx = h;
                        true
                    } else {
                        false
                    }
                } else {
                    false
                }
            };
            if changed {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            TRACK_LEAVE.with(|t| *t.borrow_mut() = false);
            let changed = {
                let mut g = STATE.lock();
                if let Some(s) = g.as_mut() {
                    if s.hover_idx.take().is_some() {
                        true
                    } else {
                        false
                    }
                } else {
                    false
                }
            };
            if changed {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as i16) as f32;
            let scale = dpi_scale(hwnd);
            let changed = {
                let mut g = STATE.lock();
                if let Some(s) = g.as_mut() {
                    let max_scroll = (s.content_h - s.view_h).max(0.0);
                    let next = (s.scroll_y - (delta / 120.0) * pxf(48.0, scale)).clamp(0.0, max_scroll);
                    if (next - s.scroll_y).abs() > 0.5 {
                        s.scroll_y = next;
                        true
                    } else {
                        false
                    }
                } else {
                    false
                }
            };
            if changed {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let action = {
                let g = STATE.lock();
                g.as_ref()
                    .and_then(|s| hit_test(&s.hitboxes, x, y).map(|i| s.hitboxes[i].action.clone()))
            };
            if let Some(act) = action {
                execute_action(hwnd, act);
            }
            LRESULT(0)
        }
        WM_APP_UPDATE_CHECK => {
            if lparam.0 != 0 {
                let res = Box::from_raw(lparam.0 as *mut UpdateCheckResult);
                if let Some(s) = STATE.lock().as_mut() {
                    s.update_checking = false;
                    if let Some(err) = res.error {
                        s.status_note = format!("Update check: {err}");
                    } else {
                        let newer = is_newer_version(SUITE_VERSION, &res.tag);
                        s.status_note = if newer {
                            format!("Update available: {} (current v{SUITE_VERSION})", res.tag)
                        } else {
                            format!("Win-Lite is up to date (v{SUITE_VERSION}, latest {})", res.tag)
                        };
                        s.update_result = Some((res.tag, res.html_url, newer));
                    }
                }
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            paint(hwnd);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_DESTROY => {
            D2D.with(|c| {
                if let Some(r) = c.borrow_mut().as_mut() {
                    r.release_target();
                }
            });
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => {
            let tm = WINLITE_THEME_MSG.load(Ordering::Relaxed);
            let lm = WINLITE_LANG_MSG.load(Ordering::Relaxed);
            if tm != 0 && msg == tm {
                if let Some(preset) = win_lite_core::theme::load_shared_theme_preset() {
                    let custom = reload_custom_theme();
                    if let Some(s) = STATE.lock().as_mut() {
                        s.settings.theme = preset;
                        s.settings.custom_theme = custom;
                    }
                }
                sync_window_theme(hwnd, None);
                return LRESULT(0);
            }
            if lm != 0 && msg == lm {
                let lang = reload_language();
                if let Some(s) = STATE.lock().as_mut() {
                    s.settings.language = lang;
                }
                let _ = InvalidateRect(hwnd, None, false);
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }
}

struct Snap {
    tab: SettingsTab,
    settings: SuiteSettings,
    theme_mode: ThemeMode,
    palette: SettingsPalette,
    scroll_y: f32,
    prev_hover: Option<usize>,
    ram_rows: Vec<AppRamRow>,
    startup_qs: bool,
    startup_tb: bool,
    explorer_default: bool,
    update_checking: bool,
    update_result: Option<(String, String, bool)>,
    status_note: String,
}

fn push_card_hitbox(hitboxes: &mut Vec<HitRect>, rc: RectF, clip_top: f32, clip_bot: f32, action: Action) -> usize {
    let idx = hitboxes.len();
    let mut r = rc.to_rect();
    r.top = r.top.max(clip_top.round() as i32);
    r.bottom = r.bottom.min(clip_bot.round() as i32);
    if r.bottom > r.top && r.right > r.left {
        hitboxes.push(HitRect { rect: r, action });
    } else {
        hitboxes.push(HitRect { rect: RECT::default(), action });
    }
    idx
}

#[allow(clippy::too_many_arguments)]
fn draw_toggle_row(
    r: &D2dRenderer,
    hitboxes: &mut Vec<HitRect>,
    prev_hover: Option<usize>,
    pal: &SettingsPalette,
    scale: f32,
    x: f32,
    y: f32,
    w: f32,
    title: &str,
    desc: &str,
    on: bool,
    clip_top: f32,
    clip_bot: f32,
    action: Action,
) -> f32 {
    let h = pxf(56.0, scale);
    let rc = RectF::new(x, y, w, h);
    let idx = push_card_hitbox(hitboxes, rc, clip_top, clip_bot, action);
    if y + h >= clip_top && y <= clip_bot {
        let hovered = prev_hover == Some(idx);
        r.draw_liquid_glass_panel(
            rc,
            pxf(10.0, scale),
            if hovered { pal.hover } else { pal.card_top },
            pal.card_bot,
            pal.sheen_top,
            pal.rim_top,
            pal.rim_mid,
            pal.rim_bot,
        );
        r.draw_text(
            title,
            RectF::new(x + pxf(16.0, scale), y + pxf(10.0, scale), w - pxf(96.0, scale), pxf(20.0, scale)),
            pxf(13.0, scale),
            FontKind::Medium,
            Align::Left,
            pal.text,
            true,
        );
        r.draw_text(
            desc,
            RectF::new(x + pxf(16.0, scale), y + pxf(30.0, scale), w - pxf(96.0, scale), pxf(16.0, scale)),
            pxf(11.0, scale),
            FontKind::Regular,
            Align::Left,
            pal.muted,
            true,
        );
        let tw = pxf(42.0, scale);
        let th = pxf(22.0, scale);
        let trc = RectF::new(x + w - tw - pxf(16.0, scale), y + (h - th) * 0.5, tw, th);
        r.fill_rounded_rect(trc, th * 0.5, if on { pal.accent } else { pal.toggle_off });
        let kr = (th - pxf(6.0, scale)) * 0.5;
        let kcx = if on {
            trc.x + trc.w - kr - pxf(3.0, scale)
        } else {
            trc.x + kr + pxf(3.0, scale)
        };
        r.fill_circle(kcx, trc.y + th * 0.5, kr, pal.toggle_knob);
    }
    y + h + pxf(8.0, scale)
}

#[allow(clippy::too_many_arguments)]
fn draw_stepper_row(
    r: &D2dRenderer,
    hitboxes: &mut Vec<HitRect>,
    prev_hover: Option<usize>,
    pal: &SettingsPalette,
    scale: f32,
    x: f32,
    y: f32,
    w: f32,
    title: &str,
    desc: &str,
    value_txt: &str,
    clip_top: f32,
    clip_bot: f32,
    dec_action: Action,
    inc_action: Action,
) -> f32 {
    let h = pxf(56.0, scale);
    let rc = RectF::new(x, y, w, h);
    if y + h >= clip_top && y <= clip_bot {
        r.draw_liquid_glass_panel(
            rc,
            pxf(10.0, scale),
            pal.card_top,
            pal.card_bot,
            pal.sheen_top,
            pal.rim_top,
            pal.rim_mid,
            pal.rim_bot,
        );
        r.draw_text(
            title,
            RectF::new(x + pxf(16.0, scale), y + pxf(10.0, scale), w - pxf(180.0, scale), pxf(20.0, scale)),
            pxf(13.0, scale),
            FontKind::Medium,
            Align::Left,
            pal.text,
            true,
        );
        r.draw_text(
            desc,
            RectF::new(x + pxf(16.0, scale), y + pxf(30.0, scale), w - pxf(180.0, scale), pxf(16.0, scale)),
            pxf(11.0, scale),
            FontKind::Regular,
            Align::Left,
            pal.muted,
            true,
        );
        let btn_sz = pxf(28.0, scale);
        let btn_y = y + (h - btn_sz) * 0.5;
        let inc_rc = RectF::new(x + w - pxf(16.0, scale) - btn_sz, btn_y, btn_sz, btn_sz);
        let val_w = pxf(62.0, scale);
        let val_rc = RectF::new(inc_rc.x - val_w - pxf(6.0, scale), btn_y, val_w, btn_sz);
        let dec_rc = RectF::new(val_rc.x - btn_sz - pxf(6.0, scale), btn_y, btn_sz, btn_sz);

        let dec_idx = push_card_hitbox(hitboxes, dec_rc, clip_top, clip_bot, dec_action);
        r.fill_rounded_rect(dec_rc, pxf(7.0, scale), if prev_hover == Some(dec_idx) { pal.hover } else { pal.toggle_off });
        r.draw_text("−", dec_rc, pxf(14.0, scale), FontKind::SemiBold, Align::Center, pal.text, false);

        r.draw_text(value_txt, val_rc, pxf(12.5, scale), FontKind::SemiBold, Align::Center, pal.text, false);

        let inc_idx = push_card_hitbox(hitboxes, inc_rc, clip_top, clip_bot, inc_action);
        r.fill_rounded_rect(inc_rc, pxf(7.0, scale), if prev_hover == Some(inc_idx) { pal.hover } else { pal.toggle_off });
        r.draw_text("+", inc_rc, pxf(14.0, scale), FontKind::SemiBold, Align::Center, pal.text, false);
    }
    y + h + pxf(8.0, scale)
}

#[allow(clippy::too_many_arguments)]
fn draw_action_button(
    r: &D2dRenderer,
    hitboxes: &mut Vec<HitRect>,
    prev_hover: Option<usize>,
    pal: &SettingsPalette,
    scale: f32,
    rc: RectF,
    label: &str,
    accent: bool,
    clip_top: f32,
    clip_bot: f32,
    action: Action,
) {
    draw_action_button_styled(r, hitboxes, prev_hover, pal, scale, rc, label, accent, false, clip_top, clip_bot, action);
}

#[allow(clippy::too_many_arguments)]
fn draw_action_button_styled(
    r: &D2dRenderer,
    hitboxes: &mut Vec<HitRect>,
    prev_hover: Option<usize>,
    pal: &SettingsPalette,
    scale: f32,
    rc: RectF,
    label: &str,
    accent: bool,
    danger: bool,
    clip_top: f32,
    clip_bot: f32,
    action: Action,
) {
    let idx = push_card_hitbox(hitboxes, rc, clip_top, clip_bot, action);
    if rc.y + rc.h >= clip_top && rc.y <= clip_bot {
        let hovered = prev_hover == Some(idx);
        if accent {
            r.fill_rounded_rect(rc, pxf(8.0, scale), if hovered { pal.accent_deep } else { pal.accent });
            r.draw_text(label, rc, pxf(12.0, scale), FontKind::SemiBold, Align::Center, pal.accent_text, true);
        } else {
            r.draw_liquid_glass_panel(
                rc,
                pxf(8.0, scale),
                if hovered { pal.hover } else { pal.card_top },
                pal.card_bot,
                pal.sheen_top,
                if danger { pal.danger_badge.with_alpha(0.55) } else { pal.rim_top },
                pal.rim_mid,
                pal.rim_bot,
            );
            let txt_col = if danger { pal.danger_badge } else { pal.text };
            r.draw_text(label, rc, pxf(12.0, scale), FontKind::Medium, Align::Center, txt_col, true);
        }
    }
}

unsafe fn paint(hwnd: HWND) {
    let snap = {
        let g = STATE.lock();
        let Some(s) = g.as_ref() else {
            return;
        };
        Snap {
            tab: s.tab,
            settings: s.settings.clone(),
            theme_mode: s.theme_mode,
            palette: s.palette,
            scroll_y: s.scroll_y,
            prev_hover: s.hover_idx,
            ram_rows: s.ram_rows.clone(),
            startup_qs: s.startup_qs,
            startup_tb: s.startup_tb,
            explorer_default: s.explorer_default,
            update_checking: s.update_checking,
            update_result: s.update_result.clone(),
            status_note: s.status_note.clone(),
        }
    };

    let mut client = RECT::default();
    let _ = GetClientRect(hwnd, &mut client);
    let width = (client.right - client.left).max(1) as f32;
    let height = (client.bottom - client.top).max(1) as f32;
    let scale = dpi_scale(hwnd);
    let pal = snap.palette;

    let mut hitboxes = Vec::with_capacity(64);
    let mut new_content_h = 0.0f32;
    let mut new_view_h = 400.0f32;

    D2D.with(|cell| {
        let mut opt = cell.borrow_mut();
        if opt.is_none() {
            *opt = D2dRenderer::new(hwnd).ok();
        }
        let Some(r) = opt.as_mut() else {
            return;
        };
        if r.begin_draw().is_err() {
            return;
        }
        r.set_use_squircles(snap.settings.theme.use_squircles());
        r.clear(ColorF::rgba(0.0, 0.0, 0.0, 0.0));

        // Background
        r.fill_rounded_gradient_v(RectF::new(0.0, 0.0, width, height), 0.0, pal.bg_top, pal.bg_bot);

        // Sidebar
        let sb_w = pxf(SIDEBAR_W, scale);
        r.fill_rounded_gradient_v(RectF::new(0.0, 0.0, sb_w, height), 0.0, pal.sidebar_top, pal.sidebar_bot);
        r.draw_line(sb_w, 0.0, sb_w, height, pal.hairline, 1.0);

        r.draw_text(
            "Win-Lite",
            RectF::new(pxf(20.0, scale), pxf(18.0, scale), sb_w - pxf(32.0, scale), pxf(26.0, scale)),
            pxf(18.0, scale),
            FontKind::Bold,
            Align::Left,
            pal.text,
            false,
        );
        r.draw_text(
            "Suite Settings",
            RectF::new(pxf(20.0, scale), pxf(42.0, scale), sb_w - pxf(32.0, scale), pxf(18.0, scale)),
            pxf(11.5, scale),
            FontKind::Regular,
            Align::Left,
            pal.muted,
            false,
        );

        let mut ty = pxf(78.0, scale);
        let tab_h = pxf(40.0, scale);
        for &tab in SettingsTab::ALL {
            let trc = RectF::new(pxf(12.0, scale), ty, sb_w - pxf(24.0, scale), tab_h);
            let idx = hitboxes.len();
            let active = snap.tab == tab;
            let hovered = snap.prev_hover == Some(idx);
            if active {
                r.fill_rounded_rect(trc, pxf(9.0, scale), pal.active_bg);
                r.fill_rounded_rect(
                    RectF::new(trc.x + pxf(4.0, scale), trc.y + pxf(10.0, scale), pxf(3.0, scale), trc.h - pxf(20.0, scale)),
                    1.5,
                    pal.accent,
                );
            } else if hovered {
                r.fill_rounded_rect(trc, pxf(9.0, scale), pal.hover);
            }
            r.draw_text(
                tab.glyph(),
                RectF::new(trc.x + pxf(14.0, scale), trc.y, pxf(22.0, scale), trc.h),
                pxf(14.0, scale),
                FontKind::Glyph,
                Align::Center,
                if active { pal.accent } else { pal.muted },
                false,
            );
            r.draw_text(
                &tab.tr_label(),
                RectF::new(trc.x + pxf(42.0, scale), trc.y, trc.w - pxf(48.0, scale), trc.h),
                pxf(13.0, scale),
                if active { FontKind::SemiBold } else { FontKind::Medium },
                Align::Left,
                pal.text,
                true,
            );
            hitboxes.push(HitRect {
                rect: trc.to_rect(),
                action: Action::SelectTab(tab),
            });
            ty += tab_h + pxf(4.0, scale);
        }

        // Footer mode pill in sidebar
        let mode_lbl = format!(
            "{} · {}",
            snap.settings.theme.label(),
            if snap.theme_mode == ThemeMode::Dark { "Dark" } else { "Light" }
        );
        r.draw_text(
            &mode_lbl,
            RectF::new(pxf(16.0, scale), height - pxf(34.0, scale), sb_w - pxf(32.0, scale), pxf(20.0, scale)),
            pxf(10.5, scale),
            FontKind::Regular,
            Align::Left,
            pal.muted,
            true,
        );

        // Content header
        let cx = sb_w + pxf(28.0, scale);
        let cw = (width - cx - pxf(28.0, scale)).max(240.0);
        r.draw_text(
            &snap.tab.tr_label(),
            RectF::new(cx, pxf(18.0, scale), cw, pxf(30.0, scale)),
            pxf(22.0, scale),
            FontKind::Bold,
            Align::Left,
            pal.text,
            false,
        );
        r.draw_text(
            &snap.tab.tr_subtitle(),
            RectF::new(cx, pxf(48.0, scale), cw, pxf(18.0, scale)),
            pxf(12.0, scale),
            FontKind::Regular,
            Align::Left,
            pal.muted,
            true,
        );

        let footer_h = if snap.status_note.is_empty() { pxf(16.0, scale) } else { pxf(36.0, scale) };
        let clip_top = pxf(78.0, scale);
        let clip_bot = (height - footer_h).max(clip_top + 40.0);
        new_view_h = clip_bot - clip_top;

        r.push_clip(RectF::new(sb_w + 1.0, clip_top, width - sb_w - 1.0, new_view_h));
        let mut y = clip_top - snap.scroll_y + pxf(4.0, scale);
        let y_start = y;

        match snap.tab {
            SettingsTab::Appearance => {
                // Top utility row: Display Language selector + 1-click Reset to Default Theme
                let util_h = pxf(56.0, scale);
                let reset_w = pxf(196.0, scale);
                let gap = pxf(12.0, scale);
                let lang_w = (cw - reset_w - gap).max(200.0);
                let lang_rc = RectF::new(cx, y, lang_w, util_h);
                let pill = RectF::new(cx + lang_w - pxf(162.0, scale), y + pxf(14.0, scale), pxf(148.0, scale), pxf(28.0, scale));
                let lang_idx = push_card_hitbox(&mut hitboxes, lang_rc, clip_top, clip_bot, Action::OpenLanguageMenu(pill.to_rect()));
                if y + util_h >= clip_top && y <= clip_bot {
                    r.draw_liquid_glass_panel(
                        lang_rc,
                        pxf(10.0, scale),
                        if snap.prev_hover == Some(lang_idx) { pal.hover } else { pal.card_top },
                        pal.card_bot,
                        pal.sheen_top,
                        pal.rim_top,
                        pal.rim_mid,
                        pal.rim_bot,
                    );
                    r.draw_text(
                        &tr("settings.language_title", "Display Language"),
                        RectF::new(cx + pxf(14.0, scale), y + pxf(9.0, scale), lang_w - pxf(184.0, scale), pxf(20.0, scale)),
                        pxf(13.0, scale),
                        FontKind::Medium,
                        Align::Left,
                        pal.text,
                        true,
                    );
                    r.draw_text(
                        &tr("settings.language_desc", "Auto-detects Windows language or override live across all apps"),
                        RectF::new(cx + pxf(14.0, scale), y + pxf(30.0, scale), lang_w - pxf(184.0, scale), pxf(16.0, scale)),
                        pxf(10.5, scale),
                        FontKind::Regular,
                        Align::Left,
                        pal.muted,
                        true,
                    );
                    r.fill_rounded_rect(pill, pxf(8.0, scale), pal.accent);
                    r.draw_text(
                        &format!("{}  ▾", setting_display_label(&snap.settings.language)),
                        pill,
                        pxf(11.0, scale),
                        FontKind::SemiBold,
                        Align::Center,
                        pal.accent_text,
                        true,
                    );
                }
                let reset_rc = RectF::new(cx + lang_w + gap, y + pxf(8.0, scale), reset_w, pxf(40.0, scale));
                draw_action_button(
                    r,
                    &mut hitboxes,
                    snap.prev_hover,
                    &pal,
                    scale,
                    reset_rc,
                    &tr("settings.reset_default_theme", "Reset to Default Theme"),
                    false,
                    clip_top,
                    clip_bot,
                    Action::ResetDefaultTheme,
                );
                y += util_h + pxf(12.0, scale);

                let col_w = (cw - gap) * 0.5;
                let card_h = pxf(96.0, scale);
                for (i, &preset) in ThemePreset::ALL.iter().enumerate() {
                    let col = (i % 2) as f32;
                    let row = (i / 2) as f32;
                    let rx = cx + col * (col_w + gap);
                    let ry = y + row * (card_h + gap);
                    let rc = RectF::new(rx, ry, col_w, card_h);
                    let idx = push_card_hitbox(&mut hitboxes, rc, clip_top, clip_bot, Action::SelectTheme(preset));
                    if ry + card_h >= clip_top && ry <= clip_bot {
                        let meta = preset.meta();
                        let display_name = if preset == ThemePreset::Default {
                            tr("theme.default_name", meta.name)
                        } else {
                            meta.name.to_string()
                        };
                        let display_sub = if preset == ThemePreset::Default {
                            tr("theme.default_subtitle", meta.subtitle)
                        } else {
                            meta.subtitle.to_string()
                        };
                        let selected = snap.settings.theme == preset;
                        let hovered = snap.prev_hover == Some(idx);
                        r.draw_liquid_glass_panel(
                            rc,
                            pxf(12.0, scale),
                            if selected { pal.active_bg } else if hovered { pal.hover } else { pal.card_top },
                            pal.card_bot,
                            pal.sheen_top,
                            if selected { pal.accent } else { pal.rim_top },
                            pal.rim_mid,
                            pal.rim_bot,
                        );
                        // Swatch trio
                        let sw = pxf(36.0, scale);
                        let sh = pxf(26.0, scale);
                        let sw_rc = RectF::new(rx + pxf(14.0, scale), ry + pxf(14.0, scale), sw, sh);
                        r.fill_rounded_rect(sw_rc, pxf(6.0, scale), ColorF::from_rgb(meta.swatch_bg, 1.0));
                        r.fill_rounded_rect(
                            RectF::new(sw_rc.x + pxf(4.0, scale), sw_rc.y + pxf(6.0, scale), pxf(16.0, scale), pxf(14.0, scale)),
                            pxf(3.0, scale),
                            ColorF::from_rgb(meta.swatch_panel, 1.0),
                        );
                        r.fill_circle(sw_rc.x + sw - pxf(8.0, scale), sw_rc.y + sh * 0.5, pxf(5.0, scale), ColorF::from_rgb(meta.swatch_accent, 1.0));

                        r.draw_text(
                            &display_name,
                            RectF::new(rx + pxf(60.0, scale), ry + pxf(12.0, scale), col_w - pxf(74.0, scale), pxf(20.0, scale)),
                            pxf(13.0, scale),
                            FontKind::SemiBold,
                            Align::Left,
                            pal.text,
                            true,
                        );
                        r.draw_text(
                            &display_sub,
                            RectF::new(rx + pxf(14.0, scale), ry + pxf(46.0, scale), col_w - pxf(28.0, scale), pxf(18.0, scale)),
                            pxf(11.0, scale),
                            FontKind::Regular,
                            Align::Left,
                            pal.muted,
                            true,
                        );
                        let badge = format!("{}  ·  {}", meta.material_label, meta.ram_estimate);
                        r.draw_text(
                            &badge,
                            RectF::new(rx + pxf(14.0, scale), ry + pxf(68.0, scale), col_w - pxf(28.0, scale), pxf(16.0, scale)),
                            pxf(10.5, scale),
                            FontKind::Medium,
                            Align::Left,
                            if selected { pal.accent } else { pal.muted },
                            true,
                        );
                    }
                }
                let rows = (ThemePreset::ALL.len() + 1) / 2;
                y += rows as f32 * (card_h + gap);

                // Built-in Theme Creator studio
                let custom = snap.settings.custom_theme;
                y += pxf(8.0, scale);
                if y + pxf(42.0, scale) >= clip_top && y <= clip_bot {
                    r.draw_line(cx, y, cx + cw, y, pal.hairline, 1.0);
                    r.draw_text(
                        &tr("settings.theme_creator", "Theme Creator"),
                        RectF::new(cx, y + pxf(12.0, scale), cw, pxf(22.0, scale)),
                        pxf(16.0, scale),
                        FontKind::Bold,
                        Align::Left,
                        pal.text,
                        false,
                    );
                    r.draw_text(
                        &tr("settings.theme_creator_desc", "Customize base, accent, backdrop & opacity — saves live across all Win-Lite apps"),
                        RectF::new(cx, y + pxf(35.0, scale), cw, pxf(16.0, scale)),
                        pxf(11.0, scale),
                        FontKind::Regular,
                        Align::Left,
                        pal.muted,
                        true,
                    );
                }
                y += pxf(60.0, scale);

                // Live Mini Preview Card
                let prev_h = pxf(84.0, scale);
                let prev_rc = RectF::new(cx, y, cw, prev_h);
                if y + prev_h >= clip_top && y <= clip_bot {
                    let prev_op = custom.clamped_opacity();
                    let prev_base = RgbColor::from_hex(custom.base_hex);
                    let prev_panel = RgbColor::from_hex(custom.panel_hex);
                    let prev_acc = RgbColor::from_hex(custom.accent_hex);
                    let prev_text = if custom.light_mode {
                        ColorF::hex_alpha(0x11151E, 0.96)
                    } else {
                        ColorF::hex_alpha(0xF7F9FC, 0.98)
                    };
                    let prev_muted = if custom.light_mode {
                        ColorF::hex_alpha(0x3B4457, 0.88)
                    } else {
                        ColorF::hex_alpha(0xCBD5E8, 0.86)
                    };
                    let prev_acc_text = if prev_acc.relative_luminance() > 0.56 {
                        ColorF::hex_alpha(0x0B0E14, 0.98)
                    } else {
                        ColorF::rgb_u8(255, 255, 255, 0.98)
                    };
                    let prev_radius = if custom.use_squircles {
                        pxf(14.0, scale)
                    } else {
                        pxf(6.0, scale)
                    };
                    let prev_bot = if custom.light_mode {
                        prev_base.blend(RgbColor::new(210, 220, 236), 0.35)
                    } else {
                        prev_base.blend(RgbColor::new(0, 0, 0), 0.28)
                    };
                    let rim = if custom.light_mode {
                        ColorF::hex_alpha(0xFFFFFF, 0.82)
                    } else {
                        ColorF::rgb_u8(255, 255, 255, 0.34)
                    };
                    r.draw_liquid_glass_panel(
                        prev_rc,
                        prev_radius,
                        ColorF::from_rgb(prev_base, prev_op.max(0.32)),
                        ColorF::from_rgb(prev_bot, (prev_op + 0.08).clamp(0.40, 1.0)),
                        ColorF::rgb_u8(255, 255, 255, if custom.light_mode { 0.36 } else { 0.12 }),
                        rim,
                        ColorF::rgb_u8(255, 255, 255, 0.16),
                        ColorF::rgb_u8(255, 255, 255, 0.06),
                    );
                    let inner_rc = RectF::new(
                        prev_rc.x + pxf(14.0, scale),
                        prev_rc.y + pxf(14.0, scale),
                        pxf(116.0, scale),
                        prev_h - pxf(28.0, scale),
                    );
                    r.fill_rounded_rect(
                        inner_rc,
                        if custom.use_squircles { pxf(10.0, scale) } else { pxf(5.0, scale) },
                        ColorF::from_rgb(prev_panel, (prev_op + 0.18).clamp(0.45, 0.96)),
                    );
                    r.fill_circle(
                        inner_rc.x + pxf(18.0, scale),
                        inner_rc.y + inner_rc.h * 0.5,
                        pxf(7.0, scale),
                        ColorF::from_rgb(prev_acc, 1.0),
                    );
                    r.draw_text(
                        "Preview",
                        RectF::new(inner_rc.x + pxf(32.0, scale), inner_rc.y, inner_rc.w - pxf(40.0, scale), inner_rc.h),
                        pxf(11.5, scale),
                        FontKind::SemiBold,
                        Align::Left,
                        prev_text,
                        false,
                    );
                    let info_x = inner_rc.x + inner_rc.w + pxf(16.0, scale);
                    let info_w = (cw - (info_x - cx) - pxf(128.0, scale)).max(80.0);
                    r.draw_text(
                        if custom.use_system_accent {
                            "Custom Theme (System Accent)"
                        } else {
                            "Custom Theme Live Preview"
                        },
                        RectF::new(info_x, prev_rc.y + pxf(18.0, scale), info_w, pxf(20.0, scale)),
                        pxf(13.0, scale),
                        FontKind::SemiBold,
                        Align::Left,
                        prev_text,
                        true,
                    );
                    let meta_str = format!(
                        "#{:06X}  ·  #{:06X}  ·  {}  ·  {}%",
                        custom.base_hex & 0x00FF_FFFF,
                        custom.accent_hex & 0x00FF_FFFF,
                        custom.backdrop.label(),
                        if custom.backdrop == BackdropKind::None { 100 } else { custom.opacity_pct },
                    );
                    r.draw_text(
                        &meta_str,
                        RectF::new(info_x, prev_rc.y + pxf(42.0, scale), info_w, pxf(18.0, scale)),
                        pxf(11.0, scale),
                        FontKind::Regular,
                        Align::Left,
                        prev_muted,
                        true,
                    );
                    let pill_rc = RectF::new(
                        prev_rc.x + prev_rc.w - pxf(112.0, scale),
                        prev_rc.y + (prev_h - pxf(30.0, scale)) * 0.5,
                        pxf(96.0, scale),
                        pxf(30.0, scale),
                    );
                    r.fill_rounded_rect(
                        pill_rc,
                        if custom.use_squircles { pxf(12.0, scale) } else { pxf(6.0, scale) },
                        ColorF::from_rgb(prev_acc, 1.0),
                    );
                    r.draw_text(
                        if custom.light_mode { "Light Ink" } else { "Dark Ink" },
                        pill_rc,
                        pxf(11.0, scale),
                        FontKind::SemiBold,
                        Align::Center,
                        prev_acc_text,
                        false,
                    );
                }
                y += prev_h + pxf(10.0, scale);

                // Base Color Swatch Row (10 swatches)
                let sw_card_h = pxf(72.0, scale);
                let base_card = RectF::new(cx, y, cw, sw_card_h);
                if y + sw_card_h >= clip_top && y <= clip_bot {
                    r.draw_liquid_glass_panel(
                        base_card,
                        pxf(10.0, scale),
                        pal.card_top,
                        pal.card_bot,
                        pal.sheen_top,
                        pal.rim_top,
                        pal.rim_mid,
                        pal.rim_bot,
                    );
                    r.draw_text(
                        "Base Color",
                        RectF::new(cx + pxf(16.0, scale), y + pxf(8.0, scale), cw - pxf(32.0, scale), pxf(18.0, scale)),
                        pxf(12.0, scale),
                        FontKind::SemiBold,
                        Align::Left,
                        pal.text,
                        false,
                    );
                }
                let sw_gap = pxf(8.0, scale);
                let sw_avail = cw - pxf(32.0, scale);
                let sw_w = ((sw_avail - sw_gap * (CUSTOM_BASE_SWATCHES.len() as f32 - 1.0))
                    / CUSTOM_BASE_SWATCHES.len() as f32)
                    .max(pxf(22.0, scale));
                let sw_h = pxf(28.0, scale);
                for (i, &(_name, hex, is_light)) in CUSTOM_BASE_SWATCHES.iter().enumerate() {
                    let sx = cx + pxf(16.0, scale) + i as f32 * (sw_w + sw_gap);
                    let sy = y + pxf(32.0, scale);
                    let src = RectF::new(sx, sy, sw_w, sw_h);
                    let idx = push_card_hitbox(
                        &mut hitboxes,
                        src,
                        clip_top,
                        clip_bot,
                        Action::SetCustomBase(hex, is_light),
                    );
                    if y + sw_card_h >= clip_top && y <= clip_bot {
                        let active = (custom.base_hex & 0x00FF_FFFF) == hex;
                        let hovered = snap.prev_hover == Some(idx);
                        r.fill_rounded_rect(src, pxf(7.0, scale), ColorF::hex_alpha(hex, 1.0));
                        r.stroke_rounded_rect(
                            src,
                            pxf(7.0, scale),
                            if active {
                                pal.accent
                            } else if hovered {
                                pal.text.with_alpha(0.65)
                            } else {
                                ColorF::rgb_u8(255, 255, 255, 0.24)
                            },
                            if active { 2.5 } else { 1.0 },
                        );
                    }
                }
                y += sw_card_h + pxf(8.0, scale);

                // Accent Color Swatch Row (10 swatches)
                let acc_card = RectF::new(cx, y, cw, sw_card_h);
                if y + sw_card_h >= clip_top && y <= clip_bot {
                    r.draw_liquid_glass_panel(
                        acc_card,
                        pxf(10.0, scale),
                        pal.card_top,
                        pal.card_bot,
                        pal.sheen_top,
                        pal.rim_top,
                        pal.rim_mid,
                        pal.rim_bot,
                    );
                    r.draw_text(
                        "Accent Color",
                        RectF::new(cx + pxf(16.0, scale), y + pxf(8.0, scale), cw - pxf(32.0, scale), pxf(18.0, scale)),
                        pxf(12.0, scale),
                        FontKind::SemiBold,
                        Align::Left,
                        pal.text,
                        false,
                    );
                }
                let asw_w = ((sw_avail - sw_gap * (CUSTOM_ACCENT_SWATCHES.len() as f32 - 1.0))
                    / CUSTOM_ACCENT_SWATCHES.len() as f32)
                    .max(pxf(22.0, scale));
                for (i, &(_name, hex)) in CUSTOM_ACCENT_SWATCHES.iter().enumerate() {
                    let sx = cx + pxf(16.0, scale) + i as f32 * (asw_w + sw_gap);
                    let sy = y + pxf(32.0, scale);
                    let src = RectF::new(sx, sy, asw_w, sw_h);
                    let idx = push_card_hitbox(
                        &mut hitboxes,
                        src,
                        clip_top,
                        clip_bot,
                        Action::SetCustomAccent(hex),
                    );
                    if y + sw_card_h >= clip_top && y <= clip_bot {
                        let active = !custom.use_system_accent
                            && (custom.accent_hex & 0x00FF_FFFF) == hex;
                        let hovered = snap.prev_hover == Some(idx);
                        r.fill_rounded_rect(src, pxf(7.0, scale), ColorF::hex_alpha(hex, 1.0));
                        r.stroke_rounded_rect(
                            src,
                            pxf(7.0, scale),
                            if active {
                                pal.text
                            } else if hovered {
                                pal.text.with_alpha(0.65)
                            } else {
                                ColorF::rgb_u8(255, 255, 255, 0.22)
                            },
                            if active { 2.5 } else { 1.0 },
                        );
                    }
                }
                y += sw_card_h + pxf(8.0, scale);

                // Backdrop Material Pills (5 pills)
                let mat_card_h = pxf(72.0, scale);
                let mat_card = RectF::new(cx, y, cw, mat_card_h);
                if y + mat_card_h >= clip_top && y <= clip_bot {
                    r.draw_liquid_glass_panel(
                        mat_card,
                        pxf(10.0, scale),
                        pal.card_top,
                        pal.card_bot,
                        pal.sheen_top,
                        pal.rim_top,
                        pal.rim_mid,
                        pal.rim_bot,
                    );
                    r.draw_text(
                        "Backdrop Material",
                        RectF::new(cx + pxf(16.0, scale), y + pxf(8.0, scale), cw - pxf(32.0, scale), pxf(18.0, scale)),
                        pxf(12.0, scale),
                        FontKind::SemiBold,
                        Align::Left,
                        pal.text,
                        false,
                    );
                }
                let p_gap = pxf(8.0, scale);
                let p_count = BackdropKind::ALL.len() as f32;
                let p_w = (sw_avail - p_gap * (p_count - 1.0)) / p_count;
                let p_h = pxf(28.0, scale);
                for (i, &bk) in BackdropKind::ALL.iter().enumerate() {
                    let px_x = cx + pxf(16.0, scale) + i as f32 * (p_w + p_gap);
                    let px_y = y + pxf(32.0, scale);
                    let prc = RectF::new(px_x, px_y, p_w, p_h);
                    let idx = push_card_hitbox(
                        &mut hitboxes,
                        prc,
                        clip_top,
                        clip_bot,
                        Action::SetCustomBackdrop(bk),
                    );
                    if y + mat_card_h >= clip_top && y <= clip_bot {
                        let active = custom.backdrop == bk;
                        let hovered = snap.prev_hover == Some(idx);
                        r.fill_rounded_rect(
                            prc,
                            pxf(14.0, scale),
                            if active {
                                pal.accent
                            } else if hovered {
                                pal.hover
                            } else {
                                ColorF::rgb_u8(255, 255, 255, 0.08)
                            },
                        );
                        if !active {
                            r.stroke_rounded_rect(prc, pxf(14.0, scale), pal.hairline, 1.0);
                        }
                        r.draw_text(
                            bk.label(),
                            prc,
                            pxf(11.0, scale),
                            if active { FontKind::SemiBold } else { FontKind::Medium },
                            Align::Center,
                            if active { pal.accent_text } else { pal.text },
                            true,
                        );
                    }
                }
                y += mat_card_h + pxf(8.0, scale);

                // Opacity Stepper
                let op_label = if custom.backdrop == BackdropKind::None {
                    "100% (Opaque)".to_string()
                } else {
                    format!("{}%", custom.opacity_pct)
                };
                y = draw_stepper_row(
                    r,
                    &mut hitboxes,
                    snap.prev_hover,
                    &pal,
                    scale,
                    cx,
                    y,
                    cw,
                    "Window Opacity",
                    "Surface tint opacity for translucent backdrops (10%–100%, step 5%)",
                    &op_label,
                    clip_top,
                    clip_bot,
                    Action::StepCustomOpacity(-1),
                    Action::StepCustomOpacity(1),
                );

                // Toggles
                y = draw_toggle_row(
                    r,
                    &mut hitboxes,
                    snap.prev_hover,
                    &pal,
                    scale,
                    cx,
                    y,
                    cw,
                    "Use System Accent",
                    "Sync custom theme accent color with Windows DWM colorization",
                    custom.use_system_accent,
                    clip_top,
                    clip_bot,
                    Action::ToggleCustomSystemAccent,
                );
                y = draw_toggle_row(
                    r,
                    &mut hitboxes,
                    snap.prev_hover,
                    &pal,
                    scale,
                    cx,
                    y,
                    cw,
                    "Light Mode",
                    "Use dark ink and bright highlights on light custom bases",
                    custom.light_mode,
                    clip_top,
                    clip_bot,
                    Action::ToggleCustomLightMode,
                );
                y = draw_toggle_row(
                    r,
                    &mut hitboxes,
                    snap.prev_hover,
                    &pal,
                    scale,
                    cx,
                    y,
                    cw,
                    "Squircle Corners",
                    "Use continuous superellipse corners across Win-Lite surfaces",
                    custom.use_squircles,
                    clip_top,
                    clip_bot,
                    Action::ToggleCustomSquircles,
                );

                // Action Buttons
                y += pxf(6.0, scale);
                let bw = (cw - pxf(8.0, scale)) * 0.5;
                let bh = pxf(36.0, scale);
                draw_action_button(
                    r,
                    &mut hitboxes,
                    snap.prev_hover,
                    &pal,
                    scale,
                    RectF::new(cx, y, bw, bh),
                    "Apply Custom Theme",
                    true,
                    clip_top,
                    clip_bot,
                    Action::ApplyCustomTheme,
                );
                draw_action_button(
                    r,
                    &mut hitboxes,
                    snap.prev_hover,
                    &pal,
                    scale,
                    RectF::new(cx + bw + pxf(8.0, scale), y, bw, bh),
                    "Reset Custom Defaults",
                    false,
                    clip_top,
                    clip_bot,
                    Action::ResetCustomTheme,
                );
                y += bh + pxf(12.0, scale);
            }
            SettingsTab::QuickSearch => {
                let qs = &snap.settings.quicksearch;
                // Hotkey row
                let hk_rc = RectF::new(cx, y, cw, pxf(56.0, scale));
                let hk_idx = push_card_hitbox(&mut hitboxes, hk_rc, clip_top, clip_bot, Action::CycleQsHotkey);
                if y + hk_rc.h >= clip_top && y <= clip_bot {
                    r.draw_liquid_glass_panel(
                        hk_rc,
                        pxf(10.0, scale),
                        if snap.prev_hover == Some(hk_idx) { pal.hover } else { pal.card_top },
                        pal.card_bot,
                        pal.sheen_top,
                        pal.rim_top,
                        pal.rim_mid,
                        pal.rim_bot,
                    );
                    r.draw_text("Spotlight Hotkey", RectF::new(cx + pxf(16.0, scale), y + pxf(10.0, scale), cw - pxf(140.0, scale), pxf(20.0, scale)), pxf(13.0, scale), FontKind::Medium, Align::Left, pal.text, false);
                    r.draw_text("Click to cycle Alt+Space / Ctrl+Space / Win+Q (applied live)", RectF::new(cx + pxf(16.0, scale), y + pxf(30.0, scale), cw - pxf(140.0, scale), pxf(16.0, scale)), pxf(11.0, scale), FontKind::Regular, Align::Left, pal.muted, true);
                    let pill = RectF::new(cx + cw - pxf(116.0, scale), y + pxf(14.0, scale), pxf(100.0, scale), pxf(28.0, scale));
                    r.fill_rounded_rect(pill, pxf(8.0, scale), pal.accent);
                    r.draw_text(&qs.hotkey, pill, pxf(12.0, scale), FontKind::SemiBold, Align::Center, pal.accent_text, false);
                }
                y += pxf(64.0, scale);

                y = draw_toggle_row(r, &mut hitboxes, snap.prev_hover, &pal, scale, cx, y, cw, "Intercept Win Key", "Open QuickSearch Start Menu when pressing Windows key", qs.intercept_win_key, clip_top, clip_bot, Action::ToggleQsWinKey);
                y = draw_toggle_row(r, &mut hitboxes, snap.prev_hover, &pal, scale, cx, y, cw, "Intercept Win+S", "Open QuickSearch Spotlight instead of stock Windows Search", qs.intercept_win_s, clip_top, clip_bot, Action::ToggleQsWinS);
                y = draw_toggle_row(r, &mut hitboxes, snap.prev_hover, &pal, scale, cx, y, cw, "Intercept Win+E", "Open Rust Explorer instead of stock File Explorer", qs.intercept_win_e, clip_top, clip_bot, Action::ToggleQsWinE);
                y = draw_toggle_row(r, &mut hitboxes, snap.prev_hover, &pal, scale, cx, y, cw, "Freeze Windows Search (Guardian)", "Suspend Windows Search (SearchHost / SearchApp)", qs.freeze_windows_search, clip_top, clip_bot, Action::ToggleQsFreeze);
                y = draw_toggle_row(r, &mut hitboxes, snap.prev_hover, &pal, scale, cx, y, cw, "Use NTFS USN Journal (Opt-in)", "Experimental MFT indexer (requires elevated privileges)", qs.use_usn_journal, clip_top, clip_bot, Action::ToggleQsUsn);
                y = draw_toggle_row(r, &mut hitboxes, snap.prev_hover, &pal, scale, cx, y, cw, "Web Search Fallback", "Offer browser web search when no local match ranks high", qs.enable_web_fallback, clip_top, clip_bot, Action::ToggleQsWeb);
                y = draw_toggle_row(r, &mut hitboxes, snap.prev_hover, &pal, scale, cx, y, cw, "Show System Tray Icon", "Display QuickSearch icon in the notification area", qs.show_tray_icon, clip_top, clip_bot, Action::ToggleQsTray);
                y = draw_toggle_row(r, &mut hitboxes, snap.prev_hover, &pal, scale, cx, y, cw, "Persist HKCU Settings", "Re-apply user-level shell integration flags on startup", qs.persist_settings, clip_top, clip_bot, Action::ToggleQsPersist);
                y = draw_stepper_row(r, &mut hitboxes, snap.prev_hover, &pal, scale, cx, y, cw, "Index Max Depth", "Maximum subfolder depth for file indexing (3–8)", &qs.max_depth.to_string(), clip_top, clip_bot, Action::StepQsDepth(-1), Action::StepQsDepth(1));
                y = draw_stepper_row(r, &mut hitboxes, snap.prev_hover, &pal, scale, cx, y, cw, "Max Search Results", "Maximum results returned per query (8–24)", &qs.max_results.to_string(), clip_top, clip_bot, Action::StepQsResults(-2), Action::StepQsResults(2));

                y += pxf(6.0, scale);
                let bw = (cw - pxf(8.0, scale)) * 0.5;
                let bh = pxf(36.0, scale);
                draw_action_button(r, &mut hitboxes, snap.prev_hover, &pal, scale, RectF::new(cx, y, bw, bh), "Rebuild Index", false, clip_top, clip_bot, Action::RebuildQsIndex);
                draw_action_button(r, &mut hitboxes, snap.prev_hover, &pal, scale, RectF::new(cx + bw + pxf(8.0, scale), y, bw, bh), "Open config.toml", false, clip_top, clip_bot, Action::OpenQsConfig);
                y += bh + pxf(8.0, scale);
                draw_action_button(r, &mut hitboxes, snap.prev_hover, &pal, scale, RectF::new(cx, y, bw, bh), "Restart QuickSearch", true, clip_top, clip_bot, Action::RestartQs);
                draw_action_button_styled(r, &mut hitboxes, snap.prev_hover, &pal, scale, RectF::new(cx + bw + pxf(8.0, scale), y, bw, bh), "Quit QuickSearch", false, true, clip_top, clip_bot, Action::QuitQs);
                y += bh + pxf(12.0, scale);
            }
            SettingsTab::Taskbar => {
                let tb = &snap.settings.taskbar;
                let pos_lbl = if tb.position == TaskbarPosition::Bottom { "Bottom" } else { "Top" };
                let align_lbl = if tb.alignment == AppAlignment::Center { "Center" } else { "Left" };

                let bw = (cw - pxf(8.0, scale)) * 0.5;
                let bh = pxf(44.0, scale);
                draw_action_button(r, &mut hitboxes, snap.prev_hover, &pal, scale, RectF::new(cx, y, bw, bh), &format!("Position: {pos_lbl}"), false, clip_top, clip_bot, Action::ToggleTbPosition);
                draw_action_button(r, &mut hitboxes, snap.prev_hover, &pal, scale, RectF::new(cx + bw + pxf(8.0, scale), y, bw, bh), &format!("Alignment: {align_lbl}"), false, clip_top, clip_bot, Action::ToggleTbAlignment);
                y += bh + pxf(10.0, scale);

                y = draw_stepper_row(r, &mut hitboxes, snap.prev_hover, &pal, scale, cx, y, cw, "Taskbar Height", "Docked bar height in logical pixels (36–64)", &format!("{} px", tb.height_px), clip_top, clip_bot, Action::StepTbHeight(-1), Action::StepTbHeight(1));
                y = draw_toggle_row(r, &mut hitboxes, snap.prev_hover, &pal, scale, cx, y, cw, "Hide Native Windows Taskbar", "Replace stock taskbar while rust-taskbar is running", tb.hide_native_taskbar, clip_top, clip_bot, Action::ToggleTbHideNative);
                y = draw_toggle_row(r, &mut hitboxes, snap.prev_hover, &pal, scale, cx, y, cw, "Show Task View Button", "Virtual desktops and open window switcher", tb.show_task_view, clip_top, clip_bot, Action::ToggleTbTaskView);
                y = draw_toggle_row(r, &mut hitboxes, snap.prev_hover, &pal, scale, cx, y, cw, "Show Tray Overflow Chevron", "Background system tray app overflow flyout", tb.show_tray_chevron, clip_top, clip_bot, Action::ToggleTbChevron);

                // System tray mode selector (cycle pill)
                let tm_rc = RectF::new(cx, y, cw, pxf(56.0, scale));
                let tm_idx = push_card_hitbox(&mut hitboxes, tm_rc, clip_top, clip_bot, Action::CycleTbTrayMode);
                if y + tm_rc.h >= clip_top && y <= clip_bot {
                    r.draw_liquid_glass_panel(
                        tm_rc,
                        pxf(10.0, scale),
                        if snap.prev_hover == Some(tm_idx) { pal.hover } else { pal.card_top },
                        pal.card_bot,
                        pal.sheen_top,
                        pal.rim_top,
                        pal.rim_mid,
                        pal.rim_bot,
                    );
                    r.draw_text("System tray mode", RectF::new(cx + pxf(16.0, scale), y + pxf(10.0, scale), cw - pxf(186.0, scale), pxf(20.0, scale)), pxf(13.0, scale), FontKind::Medium, Align::Left, pal.text, true);
                    r.draw_text("Click to cycle Hybrid / Native Overflow / Standalone Server", RectF::new(cx + pxf(16.0, scale), y + pxf(30.0, scale), cw - pxf(186.0, scale), pxf(16.0, scale)), pxf(11.0, scale), FontKind::Regular, Align::Left, pal.muted, true);
                    let pill = RectF::new(cx + cw - pxf(160.0, scale), y + pxf(14.0, scale), pxf(144.0, scale), pxf(28.0, scale));
                    r.fill_rounded_rect(pill, pxf(8.0, scale), pal.accent);
                    r.draw_text(tray_mode_label(tb.tray_mode), pill, pxf(11.5, scale), FontKind::SemiBold, Align::Center, pal.accent_text, true);
                }
                y += pxf(64.0, scale);

                y = draw_toggle_row(r, &mut hitboxes, snap.prev_hover, &pal, scale, cx, y, cw, "Show promoted tray icons", "Display promoted notification icons directly beside the chevron", tb.show_promoted_tray_icons, clip_top, clip_bot, Action::ToggleTbPromotedTray);
                y = draw_toggle_row(r, &mut hitboxes, snap.prev_hover, &pal, scale, cx, y, cw, "Show Keyboard Layout", "Input language switcher pill in tray area", tb.show_keyboard_layout, clip_top, clip_bot, Action::ToggleTbKeyboard);
                y = draw_toggle_row(r, &mut hitboxes, snap.prev_hover, &pal, scale, cx, y, cw, "24-Hour Clock", "Use 24-hour time format instead of AM/PM", tb.use_24h_clock, clip_top, clip_bot, Action::ToggleTb24h);
                y = draw_toggle_row(r, &mut hitboxes, snap.prev_hover, &pal, scale, cx, y, cw, "Show Clock Seconds", "Display seconds in the taskbar clock", tb.show_clock_seconds, clip_top, clip_bot, Action::ToggleTbSeconds);
                y = draw_toggle_row(r, &mut hitboxes, snap.prev_hover, &pal, scale, cx, y, cw, "Volume & Brightness OSD", "Show pill overlay when scrolling over Quick Settings", tb.enable_osd, clip_top, clip_bot, Action::ToggleTbOsd);
                y = draw_toggle_row(r, &mut hitboxes, snap.prev_hover, &pal, scale, cx, y, cw, "Smooth animations", "Animate hover, focus indicators, flyouts & transitions", tb.smooth_animations, clip_top, clip_bot, Action::ToggleTbSmoothAnim);
                y = draw_toggle_row(r, &mut hitboxes, snap.prev_hover, &pal, scale, cx, y, cw, "Hover tooltips", "Show tooltips when hovering taskbar buttons & tray icons", tb.show_tooltips, clip_top, clip_bot, Action::ToggleTbTooltips);
                y = draw_toggle_row(r, &mut hitboxes, snap.prev_hover, &pal, scale, cx, y, cw, "Auto-hide Taskbar", "Hide to screen edge; hover the edge to reveal (also in bar menu)", tb.auto_hide, clip_top, clip_bot, Action::ToggleTbAutoHide);
                y = draw_toggle_row(r, &mut hitboxes, snap.prev_hover, &pal, scale, cx, y, cw, "Auto-Hide on Fullscreen", "Drop behind fullscreen games & videos", tb.auto_hide_on_fullscreen, clip_top, clip_bot, Action::ToggleTbAutoHideFs);
                y = draw_toggle_row(r, &mut hitboxes, snap.prev_hover, &pal, scale, cx, y, cw, "Multi-Monitor", "Mirror taskbar onto secondary monitors", tb.multi_monitor, clip_top, clip_bot, Action::ToggleTbMultiMon);
                y = draw_toggle_row(r, &mut hitboxes, snap.prev_hover, &pal, scale, cx, y, cw, "Replace native Task View", "Intercept Win+Tab keyboard shortcut (Taskbar button always active)", tb.replace_task_view, clip_top, clip_bot, Action::ToggleTbReplaceTaskView);
                y = draw_toggle_row(r, &mut hitboxes, snap.prev_hover, &pal, scale, cx, y, cw, "Replace native Alt+Tab", "Intercept Alt+Tab keyboard shortcut with live window previews", tb.replace_alt_tab, clip_top, clip_bot, Action::ToggleTbReplaceAltTab);
                y = draw_toggle_row(r, &mut hitboxes, snap.prev_hover, &pal, scale, cx, y, cw, "Freeze Widgets (Guardian)", "Suspend widgets.exe / widgetservice.exe to save RAM", tb.freeze_widgets, clip_top, clip_bot, Action::ToggleTbFreezeWidgets);
                y = draw_toggle_row(r, &mut hitboxes, snap.prev_hover, &pal, scale, cx, y, cw, "Freeze ShellExperienceHost", "Optional aggressive RAM trim for stock shell host", tb.freeze_shell_experience_host, clip_top, clip_bot, Action::ToggleTbFreezeShellExp);

                y += pxf(6.0, scale);
                let b3w = (cw - pxf(16.0, scale)) / 3.0;
                let b3h = pxf(36.0, scale);
                draw_action_button(r, &mut hitboxes, snap.prev_hover, &pal, scale, RectF::new(cx, y, b3w, b3h), "Open config.toml", false, clip_top, clip_bot, Action::OpenTbConfig);
                draw_action_button(r, &mut hitboxes, snap.prev_hover, &pal, scale, RectF::new(cx + b3w + pxf(8.0, scale), y, b3w, b3h), "Restore Native Bar", false, clip_top, clip_bot, Action::RestoreNativeTb);
                draw_action_button(r, &mut hitboxes, snap.prev_hover, &pal, scale, RectF::new(cx + (b3w + pxf(8.0, scale)) * 2.0, y, b3w, b3h), "Restart Taskbar", true, clip_top, clip_bot, Action::RestartTb);
                y += b3h + pxf(12.0, scale);
            }
            SettingsTab::Explorer => {
                let ex = &snap.settings.explorer;
                y = draw_toggle_row(
                    r,
                    &mut hitboxes,
                    snap.prev_hover,
                    &pal,
                    scale,
                    cx,
                    y,
                    cw,
                    &tr("settings.explorer_default_title", "Use Rust Explorer as default"),
                    &tr(
                        "settings.explorer_default_desc",
                        "Register as HKCU folder/drive handler & Win+E; turn off to restore Windows or custom explorer",
                    ),
                    snap.explorer_default,
                    clip_top,
                    clip_bot,
                    Action::ToggleExplorerDefault,
                );
                y = draw_toggle_row(
                    r,
                    &mut hitboxes,
                    snap.prev_hover,
                    &pal,
                    scale,
                    cx,
                    y,
                    cw,
                    "Intercept Win+E",
                    "Open Rust Explorer when pressing Win+E",
                    snap.settings.quicksearch.intercept_win_e,
                    clip_top,
                    clip_bot,
                    Action::ToggleQsWinE,
                );
                y = draw_stepper_row(
                    r,
                    &mut hitboxes,
                    snap.prev_hover,
                    &pal,
                    scale,
                    cx,
                    y,
                    cw,
                    "Default UI Zoom",
                    "Persisted scale factor for Rust Explorer (75%–175%)",
                    &format!("{:.0}%", ex.zoom_scale * 100.0),
                    clip_top,
                    clip_bot,
                    Action::StepExplorerZoom(-10),
                    Action::StepExplorerZoom(10),
                );

                let geo_rc = RectF::new(cx, y, cw, pxf(64.0, scale));
                r.draw_liquid_glass_panel(geo_rc, pxf(10.0, scale), pal.card_top, pal.card_bot, pal.sheen_top, pal.rim_top, pal.rim_mid, pal.rim_bot);
                r.draw_text("Saved Window Geometry", RectF::new(cx + pxf(16.0, scale), y + pxf(12.0, scale), cw - pxf(32.0, scale), pxf(20.0, scale)), pxf(13.0, scale), FontKind::Medium, Align::Left, pal.text, false);
                let geo_txt = format!("{} × {} at ({}, {})  ·  Maximized: {}", ex.width, ex.height, ex.left, ex.top, if ex.maximized { "Yes" } else { "No" });
                r.draw_text(&geo_txt, RectF::new(cx + pxf(16.0, scale), y + pxf(34.0, scale), cw - pxf(32.0, scale), pxf(18.0, scale)), pxf(11.5, scale), FontKind::Regular, Align::Left, pal.muted, true);
                y += pxf(76.0, scale);

                let bw = (cw - pxf(8.0, scale)) * 0.5;
                let bh = pxf(36.0, scale);
                draw_action_button(r, &mut hitboxes, snap.prev_hover, &pal, scale, RectF::new(cx, y, bw, bh), "Reset Quick Access", false, clip_top, clip_bot, Action::ResetExplorerQuickAccess);
                draw_action_button(r, &mut hitboxes, snap.prev_hover, &pal, scale, RectF::new(cx + bw + pxf(8.0, scale), y, bw, bh), "Reset Geometry", false, clip_top, clip_bot, Action::ResetExplorerGeometry);
                y += bh + pxf(8.0, scale);
                draw_action_button(r, &mut hitboxes, snap.prev_hover, &pal, scale, RectF::new(cx, y, bw, bh), "Open Config Folder", false, clip_top, clip_bot, Action::OpenExplorerDir);
                draw_action_button(r, &mut hitboxes, snap.prev_hover, &pal, scale, RectF::new(cx + bw + pxf(8.0, scale), y, bw, bh), "Launch Explorer", true, clip_top, clip_bot, Action::OpenExplorer);
                y += bh + pxf(12.0, scale);
            }
            SettingsTab::System => {
                if let Some(ms) = query_memory_status() {
                    let sys_rc = RectF::new(cx, y, cw, pxf(68.0, scale));
                    r.draw_liquid_glass_panel(sys_rc, pxf(12.0, scale), pal.card_top, pal.card_bot, pal.sheen_top, pal.rim_top, pal.rim_mid, pal.rim_bot);
                    r.draw_text("System Physical Memory", RectF::new(cx + pxf(16.0, scale), y + pxf(12.0, scale), cw - pxf(150.0, scale), pxf(20.0, scale)), pxf(13.5, scale), FontKind::SemiBold, Align::Left, pal.text, false);
                    let ram_txt = format!("{}% used  ·  {:.1} / {:.1} GB", ms.load_pct, ms.used_gb, ms.total_gb);
                    let col = if ms.load_pct >= 90 { pal.danger_badge } else if ms.load_pct >= 75 { pal.warn_badge } else { pal.ok_badge };
                    r.draw_text(&ram_txt, RectF::new(cx + pxf(16.0, scale), y + pxf(36.0, scale), cw - pxf(150.0, scale), pxf(18.0, scale)), pxf(12.0, scale), FontKind::Medium, Align::Left, col, false);
                    draw_action_button(r, &mut hitboxes, snap.prev_hover, &pal, scale, RectF::new(cx + cw - pxf(128.0, scale), y + pxf(18.0, scale), pxf(112.0, scale), pxf(32.0, scale)), "Refresh RAM", false, clip_top, clip_bot, Action::RefreshRam);
                    y += pxf(80.0, scale);
                }

                // Per-app RAM rows
                for row in &snap.ram_rows {
                    let rrc = RectF::new(cx, y, cw, pxf(46.0, scale));
                    r.draw_liquid_glass_panel(rrc, pxf(10.0, scale), pal.card_top, pal.card_bot, pal.sheen_top, pal.rim_top, pal.rim_mid, pal.rim_bot);
                    r.draw_text(row.name, RectF::new(cx + pxf(16.0, scale), y, pxf(180.0, scale), rrc.h), pxf(13.0, scale), FontKind::Medium, Align::Left, pal.text, true);
                    r.draw_text(row.exe, RectF::new(cx + pxf(200.0, scale), y, pxf(160.0, scale), rrc.h), pxf(11.0, scale), FontKind::Mono, Align::Left, pal.muted, true);
                    let stats = if row.running {
                        format!("{:.1} MB WS  ·  {:.1} MB Priv ({})", row.ws_mb, row.priv_mb, row.pid_count)
                    } else {
                        "Not running".to_string()
                    };
                    r.draw_text(&stats, RectF::new(cx + cw - pxf(240.0, scale), y, pxf(224.0, scale), rrc.h), pxf(11.5, scale), FontKind::Medium, Align::Right, if row.running { pal.ok_badge } else { pal.muted }, true);
                    y += pxf(52.0, scale);
                }

                y += pxf(8.0, scale);
                y = draw_toggle_row(r, &mut hitboxes, snap.prev_hover, &pal, scale, cx, y, cw, "Start QuickSearch at Login", "HKCU Run entry (reversible anytime)", snap.startup_qs, clip_top, clip_bot, Action::ToggleStartupQs);
                y = draw_toggle_row(r, &mut hitboxes, snap.prev_hover, &pal, scale, cx, y, cw, "Start Rust Taskbar at Login", "HKCU Run entry (reversible anytime)", snap.startup_tb, clip_top, clip_bot, Action::ToggleStartupTb);

                y += pxf(6.0, scale);
                let bw = (cw - pxf(24.0, scale)) / 4.0;
                let bh = pxf(34.0, scale);
                draw_action_button(r, &mut hitboxes, snap.prev_hover, &pal, scale, RectF::new(cx, y, bw, bh), "Launch QuickSearch", false, clip_top, clip_bot, Action::LaunchQs);
                draw_action_button(r, &mut hitboxes, snap.prev_hover, &pal, scale, RectF::new(cx + bw + pxf(8.0, scale), y, bw, bh), "Launch Taskbar", false, clip_top, clip_bot, Action::LaunchTb);
                draw_action_button(r, &mut hitboxes, snap.prev_hover, &pal, scale, RectF::new(cx + (bw + pxf(8.0, scale)) * 2.0, y, bw, bh), "Launch Explorer", false, clip_top, clip_bot, Action::LaunchExplorer);
                draw_action_button(r, &mut hitboxes, snap.prev_hover, &pal, scale, RectF::new(cx + (bw + pxf(8.0, scale)) * 3.0, y, bw, bh), "Open Data Dir", false, clip_top, clip_bot, Action::OpenDataDir);
                y += bh + pxf(16.0, scale);

                // Updates & Portable Backup card
                let upd_rc = RectF::new(cx, y, cw, pxf(104.0, scale));
                if y + upd_rc.h >= clip_top && y <= clip_bot {
                    r.draw_liquid_glass_panel(upd_rc, pxf(12.0, scale), pal.card_top, pal.card_bot, pal.sheen_top, pal.rim_top, pal.rim_mid, pal.rim_bot);
                    r.draw_text(&format!("Updates & Backup  ·  v{SUITE_VERSION}"), RectF::new(cx + pxf(16.0, scale), y + pxf(12.0, scale), cw - pxf(32.0, scale), pxf(20.0, scale)), pxf(13.5, scale), FontKind::SemiBold, Align::Left, pal.text, false);
                    let upd_sub = if snap.update_checking {
                        "Checking GitHub Releases...".to_string()
                    } else if let Some((tag, _, true)) = &snap.update_result {
                        format!("New release available: {tag}")
                    } else if let Some((tag, _, false)) = &snap.update_result {
                        format!("Up to date (latest: {tag})")
                    } else {
                        "Check GitHub Releases or export/import allowlisted Win-Lite configs".to_string()
                    };
                    let upd_col = match &snap.update_result {
                        Some((_, _, true)) => pal.accent,
                        _ => pal.muted,
                    };
                    r.draw_text(&upd_sub, RectF::new(cx + pxf(16.0, scale), y + pxf(34.0, scale), cw - pxf(32.0, scale), pxf(18.0, scale)), pxf(11.5, scale), FontKind::Regular, Align::Left, upd_col, true);
                }
                let ubw = (cw - pxf(48.0, scale)) / 3.0;
                let ubh = pxf(34.0, scale);
                let uby = y + pxf(58.0, scale);
                if let Some((tag, _, true)) = &snap.update_result {
                    draw_action_button(r, &mut hitboxes, snap.prev_hover, &pal, scale, RectF::new(cx + pxf(16.0, scale), uby, ubw, ubh), &format!("Open {tag}"), true, clip_top, clip_bot, Action::OpenUpdateRelease);
                } else {
                    let lbl = if snap.update_checking { "Checking..." } else { "Check for Updates" };
                    draw_action_button(r, &mut hitboxes, snap.prev_hover, &pal, scale, RectF::new(cx + pxf(16.0, scale), uby, ubw, ubh), lbl, false, clip_top, clip_bot, Action::CheckUpdates);
                }
                draw_action_button(r, &mut hitboxes, snap.prev_hover, &pal, scale, RectF::new(cx + pxf(16.0, scale) + ubw + pxf(8.0, scale), uby, ubw, ubh), "Export Backup", false, clip_top, clip_bot, Action::ExportBackup);
                draw_action_button(r, &mut hitboxes, snap.prev_hover, &pal, scale, RectF::new(cx + pxf(16.0, scale) + (ubw + pxf(8.0, scale)) * 2.0, uby, ubw, ubh), "Import Backup", false, clip_top, clip_bot, Action::ImportBackup);
                y += upd_rc.h + pxf(12.0, scale);
            }
        }

        new_content_h = (y - y_start).max(0.0);
        r.pop_clip();

        if !snap.status_note.is_empty() {
            r.draw_line(sb_w + 1.0, clip_bot, width, clip_bot, pal.hairline, 1.0);
            r.draw_text(
                &snap.status_note,
                RectF::new(cx, clip_bot, cw, footer_h),
                pxf(11.5, scale),
                FontKind::Medium,
                Align::Left,
                pal.accent,
                true,
            );
        }

        let _ = r.end_draw();
    });

    if let Some(s) = STATE.lock().as_mut() {
        s.hitboxes = hitboxes;
        s.content_h = new_content_h;
        s.view_h = new_view_h;
        let max_scroll = (new_content_h - new_view_h).max(0.0);
        if s.scroll_y > max_scroll {
            s.scroll_y = max_scroll;
        }
    }
}
