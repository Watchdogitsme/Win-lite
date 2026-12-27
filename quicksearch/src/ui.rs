use crate::d2d::{Align, ColorF, D2dRenderer, FontKind, RectF};
use crate::guardian;
use crate::indexer;
use crate::win_util::{
    apply_acrylic_glass, apply_window_shape, copy_to_clipboard, ensure_persistent_settings,
    force_foreground, format_pwstr_buffer, is_startup_enabled, launch_entry_async,
    launch_entry_elevated_async, load_embedded_app_icon, module_handle, parse_hotkey,
    paste_from_clipboard, query_memory_status, run_power_action, set_startup_enabled,
    shell_execute, to_wide, trim_working_set, AsyncIconStore, IconPixels, WindowShape,
};
use parking_lot::Mutex;
use quicksearch::cache::save_default_cache;
use quicksearch::cache::win::RootWatcherGroup;
use quicksearch::clipboard::{win as clip_win, ClipboardHistory};
use quicksearch::config::{
    add_app_to_folder, compute_start_menu_rect, create_app_folder, current_unix_secs,
    delete_app_folder, folder_of_app, load_app_folders, load_clipboard_pins, load_pinned,
    move_pin_to_front, parse_taskbar_anchor_toml, pin_matches, remove_app_from_folder, remove_pin,
    rename_app_folder, reorder_pins, save_app_folders, save_clipboard_pins, save_mru, save_pinned,
    taskbar_config_path, AppFolder, Config, RecentlyInstalledStore, StartMenuAlign, StartMenuEdge,
};
use quicksearch::debounce::SearchDebounce;
use quicksearch::hotkeys::{win_shortcut_action, ShortcutModifiers, WinShortcutAction};
use quicksearch::model::{can_run_as_admin, is_secondary_app, EntryKind, IndexEntry, SearchResult};
use quicksearch::palette::{
    parse_palette_mode, query_commands, query_settings, query_windows, win as palette_win,
    PaletteMode, WindowInfo,
};
use quicksearch::search::SearchIndex;
use quicksearch::theme::{
    self, is_theme_setting_change, load_shared_theme_preset, parse_colorization_argb,
    QuickSearchPalette, Rgba, ThemeMode, ThemePreset, WINLITE_CONFIG_BROADCAST_MSG,
    WINLITE_THEME_BROADCAST_MSG,
};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::mem::{size_of, zeroed};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Instant;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, ValidateRect,
    HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST, PAINTSTRUCT,
};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, SetProcessDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, RegisterHotKey, ReleaseCapture, SendInput, SetCapture,
    TrackMouseEvent, UnregisterHotKey, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
    TME_LEAVE, TRACKMOUSEEVENT, VIRTUAL_KEY, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END,
    VK_ESCAPE, VK_HOME, VK_LEFT, VK_LWIN, VK_MENU, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_RWIN,
    VK_SHIFT, VK_TAB, VK_UP,
};
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, QUNS_APP, QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use win_lite_core::popup_menu::{show_popup_menu, MenuAlign, MenuItem};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow, DispatchMessageW,
    FindWindowExW, FindWindowW, GetClientRect, GetCursorPos, GetMessageW, GetWindowRect,
    IsWindowVisible, KillTimer, LoadCursorW, PostMessageW, PostQuitMessage, RegisterClassW,
    RegisterWindowMessageW, SetForegroundWindow, SetTimer, SetWindowPos, SetWindowsHookExW,
    ShowWindow, TranslateMessage, UnhookWindowsHookEx, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT,
    HHOOK, HICON, HWND_TOPMOST, IDC_ARROW, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, MSLLHOOKSTRUCT,
    SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, SW_SHOW, WA_INACTIVE, WH_KEYBOARD_LL,
    WH_MOUSE_LL, WM_ACTIVATE, WM_APP, WM_CHAR, WM_COMMAND, WM_COPYDATA, WM_DESTROY,
    WM_DISPLAYCHANGE, WM_DPICHANGED, WM_DWMCOLORIZATIONCOLORCHANGED, WM_ERASEBKGND, WM_HOTKEY,
    WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT,
    WM_RBUTTONUP, WM_SETTINGCHANGE, WM_SIZE, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER, WNDCLASSW,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_CAPTURECHANGED: u32 = 0x0215;
const WM_THEMECHANGED: u32 = 0x031A;
const WM_CLIPBOARDUPDATE: u32 = 0x031D;
const WM_RBUTTONDOWN: u32 = 0x0204;
const WM_MBUTTONDOWN: u32 = 0x0207;
const MK_LBUTTON_MASK: usize = 0x0001;

pub const WINDOW_CLASS_NAME: &str = "QuickSearchPopupClass";
pub const WM_APP_SHOW: u32 = WM_APP + 1;
const WM_APP_INDEX_READY: u32 = WM_APP + 2;
const WM_APP_TRAY: u32 = WM_APP + 3;
pub const WM_APP_TOGGLE_START: u32 = WM_APP + 4;
const WM_APP_OPEN_EXPLORER: u32 = WM_APP + 5;
const WM_APP_ICON_READY: u32 = WM_APP + 6;
const WM_APP_CACHE_DELTA: u32 = WM_APP + 7;
const WM_APP_REINDEX_REQUEST: u32 = WM_APP + 8;
const WM_APP_HIDE: u32 = WM_APP + 10;
const WM_APP_SHOW_SPOTLIGHT: u32 = WM_APP + 11;
const WM_APP_SEARCH_READY: u32 = WM_APP + 12;
pub const COPYDATA_SHOW_DIR: usize = 0x5153_0001;
pub const COPYDATA_SHOW_SPOTLIGHT: usize = 0x5153_0002;

const HOTKEY_ID: i32 = 1;
const TRAY_UID: u32 = 100;
const TIMER_INIT_GUARD: usize = 1;
const TIMER_GUARDIAN: usize = 2;
const TIMER_SEARCH: usize = 3;

const MENU_START: usize = 1000;
const MENU_OPEN: usize = 1001;
const MENU_EXPLORER: usize = 1002;
const MENU_FREEZE_TOGGLE: usize = 1003;
const MENU_WINHOOK_TOGGLE: usize = 1004;
const MENU_PERSIST_TOGGLE: usize = 1009;
const MENU_TRAY_TOGGLE: usize = 1010;
const MENU_REINDEX: usize = 1005;
const MENU_CONFIG: usize = 1006;
const MENU_STARTUP: usize = 1007;
const MENU_SETTINGS: usize = 1011;
const MENU_DOWNLOADS: usize = 1012;
const MENU_DOCUMENTS: usize = 1013;
const MENU_QUIT: usize = 1008;

const PWR_LOCK: usize = 3001;
const PWR_SLEEP: usize = 3002;
const PWR_RESTART: usize = 3003;
const PWR_SHUTDOWN: usize = 3004;

const CTX_OPEN: usize = 4001;
const CTX_OPEN_FOLDER: usize = 4002;
const CTX_PIN_TOGGLE: usize = 4003;
const CTX_COPY_PATH: usize = 4004;
const CTX_MOVE_FRONT: usize = 4005;
const CTX_CLEAR_RECENTLY_INSTALLED: usize = 4006;
const CTX_RUN_AS_ADMIN: usize = 4007;
const CTX_FOLDER_NEW: usize = 4010;
const CTX_FOLDER_REMOVE_APP: usize = 4011;
const CTX_FOLDER_RENAME: usize = 4012;
const CTX_FOLDER_DELETE: usize = 4013;
const CTX_CLIP_PASTE: usize = 4020;
const CTX_CLIP_COPY: usize = 4021;
const CTX_CLIP_PIN_TOGGLE: usize = 4022;
const CTX_CLIP_DELETE: usize = 4023;
const CTX_FOLDER_MOVE_BASE: usize = 4100;

const PANEL_W: i32 = 664;
const PANEL_H: i32 = 696;
const SPOTLIGHT_W: i32 = 680;
const SPOTLIGHT_BAR_H: i32 = 58;
const SPOTLIGHT_ROW_H: i32 = 48;
const SPOTLIGHT_FOOTER_H: i32 = 30;
const SPOTLIGHT_MAX_ROWS: usize = 7;
const SPOTLIGHT_EXPANDED_RADIUS: i32 = 22;

fn window_shape_for(mode: PanelMode, query_empty: bool, scale: f32) -> WindowShape {
    if mode == PanelMode::Spotlight {
        if query_empty {
            WindowShape::SpotlightPill
        } else {
            WindowShape::SpotlightExpanded(px(SPOTLIGHT_EXPANDED_RADIUS, scale))
        }
    } else {
        WindowShape::NativeRounded
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PanelMode {
    Start,
    Search,
    Spotlight,
}

#[inline]
fn is_search_like(mode: PanelMode) -> bool {
    matches!(mode, PanelMode::Search | PanelMode::Spotlight)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SearchFilter {
    All,
    Apps,
    Documents,
    Settings,
    Web,
}

impl SearchFilter {
    fn label(self) -> &'static str {
        match self {
            SearchFilter::All => "All",
            SearchFilter::Apps => "Apps",
            SearchFilter::Documents => "Documents",
            SearchFilter::Settings => "Settings",
            SearchFilter::Web => "Web",
        }
    }

    fn matches(self, kind: EntryKind) -> bool {
        match self {
            SearchFilter::All => true,
            SearchFilter::Apps => matches!(kind, EntryKind::App | EntryKind::UwpApp | EntryKind::Window),
            SearchFilter::Documents => {
                matches!(kind, EntryKind::File | EntryKind::Dir | EntryKind::Recent)
            }
            SearchFilter::Settings => {
                matches!(
                    kind,
                    EntryKind::Action | EntryKind::Calc | EntryKind::Command | EntryKind::Clipboard
                )
            }
            SearchFilter::Web => matches!(kind, EntryKind::Url | EntryKind::WebSearch),
        }
    }
}

#[derive(Clone)]
enum HitAction {
    SearchPill,
    ClearScope,
    ToggleEditPins,
    ToggleHiddenApps,
    JumpToAllApps,
    ScrollToTop,
    PinnedTile(usize, IndexEntry),
    UnpinApp(String),
    TogglePinApp(String),
    StartScrollbarTrack,
    FilterTab(SearchFilter),
    LaunchEntry(IndexEntry),
    SelectSearchRow(usize),
    PreviewOpen,
    PreviewRunAsAdmin,
    PreviewOpenFolder,
    PreviewCopyPath,
    PreviewPinToggle,
    OpenSettings,
    OpenTaskManager,
    OptionsMenu,
    PowerButton,
    RecentlyInstalledArea,
    CreateAppFolder,
    ToggleAppFolder(String),
    AllAppsRow(IndexEntry),
    RemoveFromFolder(String),
}

#[derive(Clone)]
struct HitRect {
    rect: RECT,
    action: HitAction,
    context_entry: Option<IndexEntry>,
    in_recently_installed: bool,
    context_folder_id: Option<String>,
}

static WIN_DOWN: AtomicBool = AtomicBool::new(false);
static WIN_COMBO_USED: AtomicBool = AtomicBool::new(false);
static START_BTN_CONSUMED: AtomicBool = AtomicBool::new(false);
static HOOK_WIN_KEY: AtomicBool = AtomicBool::new(true);
static HOOK_WIN_S: AtomicBool = AtomicBool::new(true);
static HOOK_WIN_E: AtomicBool = AtomicBool::new(true);
static MAIN_HWND_RAW: AtomicIsize = AtomicIsize::new(0);
static TASKBAR_CREATED_MSG: AtomicU32 = AtomicU32::new(0);
static WINLITE_THEME_MSG: AtomicU32 = AtomicU32::new(0);
static WINLITE_LANG_MSG: AtomicU32 = AtomicU32::new(0);
static WINLITE_CONFIG_MSG: AtomicU32 = AtomicU32::new(0);
static STOP_BG_WORKERS: AtomicBool = AtomicBool::new(false);
static PANEL_VISIBLE: AtomicBool = AtomicBool::new(false);
static PANEL_MENU_OPEN: AtomicBool = AtomicBool::new(false);
static QS_FULLSCREEN_ACTIVE: AtomicBool = AtomicBool::new(false);
static PANEL_RECT_L: AtomicI32 = AtomicI32::new(0);
static PANEL_RECT_T: AtomicI32 = AtomicI32::new(0);
static PANEL_RECT_R: AtomicI32 = AtomicI32::new(0);
static PANEL_RECT_B: AtomicI32 = AtomicI32::new(0);

// Cached taskbar Start button rects (up to 4 monitors * 4 coords = 16 i32s) so
// `ll_mouse_proc` never performs Win32 window queries or mutex locks.
static START_RECT_COUNT: AtomicU32 = AtomicU32::new(0);
static START_RECT_CACHE: [AtomicI32; 16] = [
    AtomicI32::new(0),
    AtomicI32::new(0),
    AtomicI32::new(0),
    AtomicI32::new(0),
    AtomicI32::new(0),
    AtomicI32::new(0),
    AtomicI32::new(0),
    AtomicI32::new(0),
    AtomicI32::new(0),
    AtomicI32::new(0),
    AtomicI32::new(0),
    AtomicI32::new(0),
    AtomicI32::new(0),
    AtomicI32::new(0),
    AtomicI32::new(0),
    AtomicI32::new(0),
];

thread_local! {
    static D2D: RefCell<Option<D2dRenderer>> = const { RefCell::new(None) };
    static TRACKING_MOUSE_LEAVE: RefCell<bool> = const { RefCell::new(false) };
}

struct AppState {
    hwnd_raw: isize,
    hook_raw: isize,
    mouse_hook_raw: isize,
    tray_icon_raw: isize,
    tray_added: bool,
    config: Config,
    index: Arc<Mutex<SearchIndex>>,
    icons: Arc<AsyncIconStore>,
    pinned_names: Vec<String>,
    app_folders: Vec<AppFolder>,
    expanded_folders: HashSet<String>,
    renaming_folder: Option<(String, String)>,
    recently_installed: RecentlyInstalledStore,
    edit_pins: bool,
    show_hidden_apps: bool,
    mode: PanelMode,
    entered_search_from_start: bool,
    search_filter: SearchFilter,
    query: String,
    scope_dir: Option<String>,
    cursor_chars: usize,
    results: Vec<SearchResult>,
    search_debounce: SearchDebounce,
    pending_search_action: Option<PendingSearchAction>,
    selected_idx: usize,
    start_scroll: i32,
    start_scroll_accum: f32,
    search_wheel_accum: i32,
    last_wheel_instant: Option<Instant>,
    start_total_h: i32,
    start_view_h: i32,
    start_all_apps_y: i32,
    scroll_track_rect: RECT,
    dragging_scrollbar: bool,
    pin_drag_candidate: Option<(i32, i32, usize, IndexEntry)>,
    pin_dragging: Option<(usize, i32, i32, String)>,
    pin_slot_rects: Vec<(usize, RECT)>,
    all_apps_drag_candidate: Option<(i32, i32, IndexEntry)>,
    all_apps_dragging: Option<(IndexEntry, i32, i32)>,
    folder_drop_rects: Vec<(String, RECT)>,
    all_apps_drop_rects: Vec<(IndexEntry, RECT)>,
    hover_idx: Option<usize>,
    hitboxes: Vec<HitRect>,
    context_target: Option<IndexEntry>,
    context_folder_id: Option<String>,
    visible: bool,
    last_show_tick: u64,
    last_hide_tick: u64,
    spotlight_anchor: Option<(i32, i32)>,
    indexing: bool,
    indexed_count: usize,
    clipboard: ClipboardHistory,
    open_windows: Vec<WindowInfo>,
    watchers: Option<RootWatcherGroup>,
    theme_preset: ThemePreset,
    theme_mode: ThemeMode,
    palette: QuickSearchPalette,
}

#[inline]
fn to_color_f(c: Rgba) -> ColorF {
    ColorF::rgba(c.r, c.g, c.b, c.a)
}

unsafe fn read_lparam_wide(lparam: LPARAM) -> Option<String> {
    let ptr = lparam.0 as usize;
    if ptr <= 0x1000 {
        return None;
    }
    let wide_ptr = ptr as *const u16;
    let mut len = 0usize;
    while len < 128 && *wide_ptr.add(len) != 0 {
        len += 1;
    }
    let slice = std::slice::from_raw_parts(wide_ptr, len);
    Some(String::from_utf16_lossy(slice))
}

unsafe fn sync_live_theme(hwnd: HWND, explicit_argb: Option<u32>) {
    let preset = load_shared_theme_preset().unwrap_or_default();
    let sys_mode = theme::win::read_system_theme_mode();
    let accent = match explicit_argb {
        Some(argb) => parse_colorization_argb(argb),
        None => theme::win::read_dwm_accent_color(),
    };
    let eff_mode = preset.effective_mode(sys_mode);
    let palette = QuickSearchPalette::from_preset(preset, sys_mode, accent);
    theme::win::apply_native_menu_theme(eff_mode);
    apply_acrylic_glass(
        hwnd,
        eff_mode,
        preset.backdrop(),
        preset.dwm_border_colorref(eff_mode),
    );
    let (visible, mode, query_empty) = {
        let mut guard = APP_STATE.lock();
        if let Some(state) = guard.as_mut() {
            state.theme_preset = preset;
            state.theme_mode = eff_mode;
            state.palette = palette;
            (state.visible, state.mode, state.query.trim().is_empty())
        } else {
            (false, PanelMode::Start, true)
        }
    };
    if visible {
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let shape = window_shape_for(mode, query_empty, dpi_scale(hwnd));
        apply_window_shape(hwnd, shape, rc.right - rc.left, rc.bottom - rc.top);
        let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, false);
    }
}

impl AppState {
    fn hwnd(&self) -> HWND {
        HWND(self.hwnd_raw as *mut _)
    }
}

static APP_STATE: Mutex<Option<AppState>> = Mutex::new(None);

#[derive(Clone, Copy)]
enum PendingSearchAction {
    Launch { ctrl: bool, shift: bool },
    Copy,
}

struct SearchCompletion {
    generation: u64,
    results: Vec<SearchResult>,
    indexed_count: usize,
}

// There is at most one worker in flight; no raw pointers in window messages.
static SEARCH_COMPLETION: Mutex<Option<SearchCompletion>> = Mutex::new(None);

pub fn run_gui(
    config: Config,
    index: Arc<Mutex<SearchIndex>>,
    initial_scope: Option<String>,
    start_spotlight: bool,
) -> Result<(), String> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(
            windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        );
    }

    // Initialize native Win32 dark/light popup menu theming before creating windows or menus.
    let initial_preset = load_shared_theme_preset().unwrap_or_default();
    let sys_mode = theme::win::read_system_theme_mode();
    let sys_accent = theme::win::read_dwm_accent_color();
    let initial_theme_mode = initial_preset.effective_mode(sys_mode);
    let initial_palette = QuickSearchPalette::from_preset(initial_preset, sys_mode, sys_accent);
    theme::win::apply_native_menu_theme(initial_theme_mode);

    let hinst = module_handle();
    let class_w = to_wide(WINDOW_CLASS_NAME);
    let title_w = to_wide("QuickSearch");
    let big_icon = load_embedded_app_icon(32);
    let tray_icon = load_embedded_app_icon(16);

    unsafe {
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: big_icon,
            lpszClassName: PCWSTR(class_w.as_ptr()),
            ..zeroed()
        };
        if RegisterClassW(&wc) == 0 {
            return Err("RegisterClassW failed".to_string());
        }

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            PCWSTR(class_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            WS_POPUP,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            PANEL_W,
            PANEL_H,
            None,
            None,
            hinst,
            None,
        )
        .map_err(|e| format!("CreateWindowExW failed: {e}"))?;

        MAIN_HWND_RAW.store(hwnd.0 as isize, Ordering::SeqCst);
        let tc_w = to_wide("TaskbarCreated");
        TASKBAR_CREATED_MSG.store(RegisterWindowMessageW(PCWSTR(tc_w.as_ptr())), Ordering::Relaxed);
        let tm_w = to_wide(WINLITE_THEME_BROADCAST_MSG);
        WINLITE_THEME_MSG.store(RegisterWindowMessageW(PCWSTR(tm_w.as_ptr())), Ordering::Relaxed);
        let lm_w = to_wide(win_lite_core::i18n::WINLITE_LANG_BROADCAST_MSG);
        WINLITE_LANG_MSG.store(RegisterWindowMessageW(PCWSTR(lm_w.as_ptr())), Ordering::Relaxed);
        win_lite_core::i18n::init_language();
        let cm_w = to_wide(WINLITE_CONFIG_BROADCAST_MSG);
        WINLITE_CONFIG_MSG.store(RegisterWindowMessageW(PCWSTR(cm_w.as_ptr())), Ordering::Relaxed);
        apply_acrylic_glass(
            hwnd,
            initial_theme_mode,
            initial_preset.backdrop(),
            initial_preset.dwm_border_colorref(initial_theme_mode),
        );

        D2D.with(|cell| {
            *cell.borrow_mut() = D2dRenderer::new(hwnd).ok();
        });

        let (mods, vk) = parse_hotkey(&config.hotkey);
        if RegisterHotKey(hwnd, HOTKEY_ID, mods, vk).is_err() {
            let (fb_mods, fb_vk) = parse_hotkey("Ctrl+Space");
            let _ = RegisterHotKey(hwnd, HOTKEY_ID, fb_mods, fb_vk);
        }

        refresh_start_rect_cache();
        sync_hook_flags(&config);
        let hook_raw = if any_win_hook_enabled(&config) {
            SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), hinst, 0)
                .map(|h| h.0 as isize)
                .unwrap_or(0)
        } else {
            0
        };
        let mouse_hook_raw = SetWindowsHookExW(WH_MOUSE_LL, Some(ll_mouse_proc), hinst, 0)
            .map(|h| h.0 as isize)
            .unwrap_or(0);

        let icons = Arc::new(AsyncIconStore::new(hwnd, WM_APP_ICON_READY));
        let show_on_start = start_spotlight || initial_scope.is_some();
        let cached_count = index.lock().len();

        let _ = clip_win::register_clipboard_listener(hwnd);
        let mut initial_clipboard = ClipboardHistory::default();
        initial_clipboard.load_pinned_texts(load_clipboard_pins());
        if let Some(clip_txt) = paste_from_clipboard(hwnd) {
            initial_clipboard.push(clip_txt, current_unix_secs());
        }

        let initial_recently_installed = RecentlyInstalledStore::load();
        let initial_pinned = load_pinned();
        let initial_app_folders = load_app_folders();

        {
            let mut guard = APP_STATE.lock();
            *guard = Some(AppState {
                hwnd_raw: hwnd.0 as isize,
                hook_raw,
                mouse_hook_raw,
                tray_icon_raw: tray_icon.0 as isize,
                tray_added: config.show_tray_icon,
                config: config.clone(),
                index: Arc::clone(&index),
                icons,
                pinned_names: initial_pinned,
                app_folders: initial_app_folders,
                expanded_folders: HashSet::new(),
                renaming_folder: None,
                recently_installed: initial_recently_installed,
                edit_pins: false,
                show_hidden_apps: false,
                mode: PanelMode::Start,
                entered_search_from_start: false,
                search_filter: SearchFilter::All,
                query: String::new(),
                scope_dir: initial_scope,
                cursor_chars: 0,
                results: Vec::new(),
                search_debounce: SearchDebounce::default(),
                pending_search_action: None,
                selected_idx: 0,
                start_scroll: 0,
                start_scroll_accum: 0.0,
                search_wheel_accum: 0,
                last_wheel_instant: None,
                start_total_h: 0,
                start_view_h: 500,
                start_all_apps_y: 420,
                scroll_track_rect: RECT::default(),
                dragging_scrollbar: false,
                pin_drag_candidate: None,
                pin_dragging: None,
                pin_slot_rects: Vec::new(),
                all_apps_drag_candidate: None,
                all_apps_dragging: None,
                folder_drop_rects: Vec::new(),
                all_apps_drop_rects: Vec::new(),
                hover_idx: None,
                hitboxes: Vec::new(),
                context_target: None,
                context_folder_id: None,
                visible: false,
                last_show_tick: 0,
                last_hide_tick: 0,
                spotlight_anchor: None,
                indexing: true,
                indexed_count: cached_count,
                clipboard: initial_clipboard,
                open_windows: Vec::new(),
                watchers: None,
                theme_preset: initial_preset,
                theme_mode: initial_theme_mode,
                palette: initial_palette,
            });
        }

        if config.show_tray_icon {
            add_tray_icon(hwnd, &config.hotkey, tray_icon);
        }

        spawn_background_reindex(hwnd, config.clone(), index);
        spawn_start_rect_refresher();

        if config.persist_settings || config.freeze_windows_search {
            let persist = config.persist_settings;
            let exp = config.resolved_file_explorer();
            std::thread::spawn(move || {
                if persist {
                    ensure_persistent_settings(true, exp.as_deref());
                }
            });
            if config.freeze_windows_search {
                let _ = SetTimer(hwnd, TIMER_INIT_GUARD, 1_500, None);
            }
            let _ = SetTimer(hwnd, TIMER_GUARDIAN, 15_000, None);
        }

        if show_on_start {
            show_panel_unlocked(PanelMode::Spotlight, initial_scope_present(&APP_STATE), false);
        } else {
            trim_working_set();
        }

        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    STOP_BG_WORKERS.store(true, Ordering::SeqCst);
    D2D.with(|cell| {
        *cell.borrow_mut() = None;
    });
    win_lite_core::d2d::shutdown_shared_factories();
    Ok(())
}

fn any_win_hook_enabled(cfg: &Config) -> bool {
    cfg.intercept_win_key || cfg.intercept_win_s || cfg.intercept_win_e
}

fn sync_hook_flags(cfg: &Config) {
    HOOK_WIN_KEY.store(cfg.intercept_win_key, Ordering::Relaxed);
    HOOK_WIN_S.store(cfg.intercept_win_s, Ordering::Relaxed);
    HOOK_WIN_E.store(cfg.intercept_win_e, Ordering::Relaxed);
}

fn spawn_start_rect_refresher() {
    STOP_BG_WORKERS.store(false, Ordering::SeqCst);
    std::thread::spawn(|| {
        while !STOP_BG_WORKERS.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(2_500));
            if STOP_BG_WORKERS.load(Ordering::Relaxed) {
                break;
            }
            refresh_start_rect_cache();
        }
    });
}

fn read_tray_start_rect(tray: HWND) -> Option<RECT> {
    if tray.0.is_null() {
        return None;
    }
    unsafe {
        if !IsWindowVisible(tray).as_bool() {
            return None;
        }
        const START_CLS: [u16; 6] = [b'S' as u16, b't' as u16, b'a' as u16, b'r' as u16, b't' as u16, 0];
        if let Ok(start_hwnd) = FindWindowExW(tray, None, PCWSTR(START_CLS.as_ptr()), PCWSTR::null()) {
            if !start_hwnd.0.is_null() {
                let mut rc = RECT::default();
                if GetWindowRect(start_hwnd, &mut rc).is_ok()
                    && rc.right > rc.left
                    && rc.bottom > rc.top
                {
                    return Some(rc);
                }
            }
        }
    }
    None
}

fn refresh_start_rect_cache() {
    const SHELL_TRAY_CLS: [u16; 14] = [
        b'S' as u16, b'h' as u16, b'e' as u16, b'l' as u16, b'l' as u16, b'_' as u16,
        b'T' as u16, b'r' as u16, b'a' as u16, b'y' as u16, b'W' as u16, b'n' as u16,
        b'd' as u16, 0,
    ];
    const SEC_TRAY_CLS: [u16; 23] = [
        b'S' as u16, b'h' as u16, b'e' as u16, b'l' as u16, b'l' as u16, b'_' as u16,
        b'S' as u16, b'e' as u16, b'c' as u16, b'o' as u16, b'n' as u16, b'd' as u16,
        b'a' as u16, b'r' as u16, b'y' as u16, b'T' as u16, b'r' as u16, b'a' as u16,
        b'y' as u16, b'W' as u16, b'n' as u16, b'd' as u16, 0,
    ];

    let mut collected = [RECT::default(); 4];
    let mut count = 0usize;

    unsafe {
        if let Ok(tray) = FindWindowW(PCWSTR(SHELL_TRAY_CLS.as_ptr()), PCWSTR::null()) {
            if let Some(rc) = read_tray_start_rect(tray) {
                collected[count] = rc;
                count += 1;
            }
        }
        let mut prev = HWND::default();
        while count < 4 {
            let Ok(sec) = FindWindowExW(None, prev, PCWSTR(SEC_TRAY_CLS.as_ptr()), PCWSTR::null()) else {
                break;
            };
            if sec.0.is_null() {
                break;
            }
            if let Some(rc) = read_tray_start_rect(sec) {
                collected[count] = rc;
                count += 1;
            }
            prev = sec;
        }
    }

    for (i, rc) in collected.iter().take(count).enumerate() {
        let base = i * 4;
        START_RECT_CACHE[base].store(rc.left, Ordering::Relaxed);
        START_RECT_CACHE[base + 1].store(rc.top, Ordering::Relaxed);
        START_RECT_CACHE[base + 2].store(rc.right, Ordering::Relaxed);
        START_RECT_CACHE[base + 3].store(rc.bottom, Ordering::Relaxed);
    }
    START_RECT_COUNT.store(count as u32, Ordering::Release);
    let fs = matches!(
        unsafe { SHQueryUserNotificationState() },
        Ok(QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_APP | QUNS_BUSY)
    );
    QS_FULLSCREEN_ACTIVE.store(fs, Ordering::Release);
}

#[inline]
fn set_cached_panel_rect(x: i32, y: i32, w: i32, h: i32) {
    PANEL_RECT_L.store(x, Ordering::Relaxed);
    PANEL_RECT_T.store(y, Ordering::Relaxed);
    PANEL_RECT_R.store(x + w, Ordering::Relaxed);
    PANEL_RECT_B.store(y + h, Ordering::Relaxed);
}

#[inline]
fn point_in_cached_panel_rect(pt: POINT) -> bool {
    let l = PANEL_RECT_L.load(Ordering::Relaxed);
    let t = PANEL_RECT_T.load(Ordering::Relaxed);
    let r = PANEL_RECT_R.load(Ordering::Relaxed);
    let b = PANEL_RECT_B.load(Ordering::Relaxed);
    pt.x >= l && pt.x < r && pt.y >= t && pt.y < b
}

fn initial_scope_present(state_lock: &Mutex<Option<AppState>>) -> bool {
    state_lock
        .lock()
        .as_ref()
        .is_some_and(|s| s.scope_dir.is_some())
}

#[inline]
fn point_in_cached_start_rect(pt: POINT) -> bool {
    let count = (START_RECT_COUNT.load(Ordering::Acquire) as usize).min(4);
    for i in 0..count {
        let base = i * 4;
        let l = START_RECT_CACHE[base].load(Ordering::Relaxed);
        let t = START_RECT_CACHE[base + 1].load(Ordering::Relaxed);
        let r = START_RECT_CACHE[base + 2].load(Ordering::Relaxed);
        let b = START_RECT_CACHE[base + 3].load(Ordering::Relaxed);
        if pt.x >= l && pt.x < r && pt.y >= t && pt.y < b {
            return true;
        }
    }
    false
}

unsafe fn inject_dummy_mask_key() {
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(0xE8),
                    wScan: 0,
                    dwFlags: Default::default(),
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(0xE8),
                    wScan: 0,
                    dwFlags: KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
    ];
    let _ = SendInput(&inputs, size_of::<INPUT>() as i32);
}

unsafe extern "system" fn ll_keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        if kb.vkCode == 0xE8 && WIN_DOWN.load(Ordering::Relaxed) {
            WIN_COMBO_USED.store(true, Ordering::SeqCst);
        }
        if (kb.flags.0 & LLKHF_INJECTED.0) == 0 {
            let msg = wparam.0 as u32;
            let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
            let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
            let is_win = kb.vkCode == VK_LWIN.0 as u32 || kb.vkCode == VK_RWIN.0 as u32;

            if is_win {
                if is_down {
                    if !WIN_DOWN.swap(true, Ordering::SeqCst) {
                        WIN_COMBO_USED.store(false, Ordering::SeqCst);
                    }
                } else if is_up {
                    let was_down = WIN_DOWN.swap(false, Ordering::SeqCst);
                    let combo_used = WIN_COMBO_USED.swap(false, Ordering::SeqCst);
                    if was_down && !combo_used && HOOK_WIN_KEY.load(Ordering::Relaxed) {
                        inject_dummy_mask_key();
                        let hwnd_raw = MAIN_HWND_RAW.load(Ordering::Relaxed);
                        if hwnd_raw != 0 {
                            let _ = PostMessageW(
                                HWND(hwnd_raw as *mut _),
                                WM_APP_TOGGLE_START,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    }
                }
            } else if is_down && WIN_DOWN.load(Ordering::Relaxed) {
                let win_still_held = (GetAsyncKeyState(VK_LWIN.0 as i32) as u16 & 0x8000) != 0
                    || (GetAsyncKeyState(VK_RWIN.0 as i32) as u16 & 0x8000) != 0;
                if !win_still_held {
                    WIN_DOWN.store(false, Ordering::SeqCst);
                    WIN_COMBO_USED.store(false, Ordering::SeqCst);
                } else {
                    WIN_COMBO_USED.store(true, Ordering::SeqCst);
                    let hwnd_raw = MAIN_HWND_RAW.load(Ordering::Relaxed);
                    if hwnd_raw != 0 && (kb.vkCode == b'S' as u32 || kb.vkCode == b'E' as u32) {
                        // The current event is S or E; modifier key-downs have
                        // already passed through the hook. Use their high-bit
                        // asynchronous state, not the current event's key state.
                        let modifiers = ShortcutModifiers {
                            shift: (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0,
                            ctrl: (GetAsyncKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0,
                            alt: (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0,
                        };
                        let message = match win_shortcut_action(
                            kb.vkCode,
                            modifiers,
                            HOOK_WIN_S.load(Ordering::Relaxed),
                            HOOK_WIN_E.load(Ordering::Relaxed),
                        ) {
                            Some(WinShortcutAction::ShowSearch) => Some(WM_APP_SHOW),
                            Some(WinShortcutAction::OpenExplorer) => Some(WM_APP_OPEN_EXPLORER),
                            None => None,
                        };
                        if let Some(message) = message {
                            inject_dummy_mask_key();
                            let _ = PostMessageW(
                                HWND(hwnd_raw as *mut _),
                                message,
                                WPARAM(0),
                                LPARAM(0),
                            );
                            return LRESULT(1);
                        }
                    }
                }
            }
        }
    }
    CallNextHookEx(HHOOK::default(), code, wparam, lparam)
}

unsafe extern "system" fn ll_mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let msg = wparam.0 as u32;
        if HOOK_WIN_KEY.load(Ordering::Relaxed) && !QS_FULLSCREEN_ACTIVE.load(Ordering::Relaxed) {
            if msg == WM_LBUTTONDOWN {
                let ms = &*(lparam.0 as *const MSLLHOOKSTRUCT);
                if point_in_cached_start_rect(ms.pt) {
                    START_BTN_CONSUMED.store(true, Ordering::SeqCst);
                    let hwnd_raw = MAIN_HWND_RAW.load(Ordering::Relaxed);
                    if hwnd_raw != 0 {
                        let _ = PostMessageW(
                            HWND(hwnd_raw as *mut _),
                            WM_APP_TOGGLE_START,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                    return LRESULT(1);
                }
            } else if msg == WM_LBUTTONUP && START_BTN_CONSUMED.swap(false, Ordering::SeqCst) {
                return LRESULT(1);
            }
        }

        if matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN)
            && PANEL_VISIBLE.load(Ordering::Relaxed)
            && !PANEL_MENU_OPEN.load(Ordering::Relaxed)
        {
            let ms = &*(lparam.0 as *const MSLLHOOKSTRUCT);
            if !point_in_cached_panel_rect(ms.pt) {
                let hwnd_raw = MAIN_HWND_RAW.load(Ordering::Relaxed);
                if hwnd_raw != 0 {
                    let _ = PostMessageW(HWND(hwnd_raw as *mut _), WM_APP_HIDE, WPARAM(0), LPARAM(0));
                }
            }
        }
    }
    CallNextHookEx(HHOOK::default(), code, wparam, lparam)
}

fn spawn_background_reindex(hwnd: HWND, config: Config, index: Arc<Mutex<SearchIndex>>) {
    let hwnd_raw = hwnd.0 as isize;
    std::thread::spawn(move || {
        let entries = indexer::build_index(&config);
        let count = entries.len();
        let _ = save_default_cache(&entries);
        {
            let mut idx = index.lock();
            idx.replace_entries(entries);
        }
        unsafe {
            let _ = PostMessageW(
                HWND(hwnd_raw as *mut _),
                WM_APP_INDEX_READY,
                WPARAM(count),
                LPARAM(0),
            );
        }
    });
}

unsafe fn add_tray_icon(hwnd: HWND, hotkey: &str, hicon: HICON) {
    let mut nid: NOTIFYICONDATAW = zeroed();
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_UID;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_APP_TRAY;
    nid.hIcon = hicon;
    let mut tip_buf = [0u16; 128];
    format_pwstr_buffer(&mut tip_buf, &format!("QuickSearch ({hotkey}) - Indexing..."));
    nid.szTip = tip_buf;
    let _ = Shell_NotifyIconW(NIM_ADD, &nid);
}

unsafe fn update_tray_tooltip(hwnd: HWND, tip: &str) {
    let mut nid: NOTIFYICONDATAW = zeroed();
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_UID;
    nid.uFlags = NIF_TIP;
    let mut tip_buf = [0u16; 128];
    format_pwstr_buffer(&mut tip_buf, tip);
    nid.szTip = tip_buf;
    let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
}

unsafe fn remove_tray_icon(hwnd: HWND) {
    let mut nid: NOTIFYICONDATAW = zeroed();
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_UID;
    let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
}

fn dpi_scale(hwnd: HWND) -> f32 {
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 {
        1.0
    } else {
        dpi as f32 / 96.0
    }
}

fn px(logical: i32, scale: f32) -> i32 {
    (logical as f32 * scale).round() as i32
}

fn pxf(logical: f32, scale: f32) -> f32 {
    (logical * scale).round()
}

fn cancel_pending_search(state: &mut AppState) {
    state.search_debounce.cancel();
    state.pending_search_action = None;
    unsafe {
        let _ = KillTimer(state.hwnd(), TIMER_SEARCH);
    }
}

fn apply_search_results(state: &mut AppState, mut results: Vec<SearchResult>) {
    if state.search_filter != SearchFilter::All {
        results.retain(|r| state.search_filter.matches(r.entry.kind));
    }
    results.truncate(8);
    state.results = results;
    if state.selected_idx >= state.results.len() {
        state.selected_idx = 0;
    }
}

fn refresh_search_results(state: &mut AppState) {
    if state.mode == PanelMode::Spotlight && state.query.trim().is_empty() {
        cancel_pending_search(state);
        state.results.clear();
        return;
    }
    let immediate = match parse_palette_mode(&state.query) {
        Some(PaletteMode::Commands(cmd)) => Some(query_commands(cmd, 8)),
        Some(PaletteMode::Windows(wq)) => Some(query_windows(&state.open_windows, wq, 16)),
        Some(PaletteMode::Settings(sq)) => Some(query_settings(sq, 16)),
        Some(PaletteMode::Clipboard(cq)) => Some(state.clipboard.query(cq, 16)),
        Some(PaletteMode::Calc(_)) | None => None,
    };
    if let Some(results) = immediate {
        cancel_pending_search(state);
        apply_search_results(state, results);
        return;
    }

    state.pending_search_action = None;
    state.results.clear();
    state.hitboxes.clear(); // Never allow clicks on a result for the previous query.
    let now = unsafe { GetTickCount64() };
    state.search_debounce.request(now, state.config.search_debounce_ms.min(1000));
    unsafe {
        let _ = SetTimer(state.hwnd(), TIMER_SEARCH, 16, None);
    }
}

fn flush_search_action(state: &mut AppState, action: PendingSearchAction) {
    state.pending_search_action = Some(action);
    state.search_debounce.flush(unsafe { GetTickCount64() });
    unsafe {
        let _ = SetTimer(state.hwnd(), TIMER_SEARCH, 16, None);
    }
}

fn start_due_search(hwnd: HWND) {
    let work = {
        let mut guard = APP_STATE.lock();
        let Some(state) = guard.as_mut() else {
            return;
        };
        if !state.visible || !is_search_like(state.mode) {
            cancel_pending_search(state);
            return;
        }
        let generation = state.search_debounce.poll(unsafe { GetTickCount64() });
        if !state.search_debounce.has_deadline() {
            unsafe {
                let _ = KillTimer(hwnd, TIMER_SEARCH);
            }
        }
        generation.map(|generation| {
            (
                generation,
                state.query.clone(),
                state.scope_dir.clone(),
                state.config.enable_web_fallback && state.scope_dir.is_none(),
                Arc::clone(&state.index),
            )
        })
    };
    let Some((generation, query, scope, web, index)) = work else {
        return;
    };
    let hwnd_raw = hwnd.0 as isize;
    std::thread::spawn(move || {
        let (results, indexed_count) = {
            let idx = index.lock();
            (idx.query_scoped(&query, 32, web, scope.as_deref()), idx.len())
        };
        *SEARCH_COMPLETION.lock() = Some(SearchCompletion {
            generation,
            results,
            indexed_count,
        });
        unsafe {
            let _ = PostMessageW(
                HWND(hwnd_raw as *mut _),
                WM_APP_SEARCH_READY,
                WPARAM(0),
                LPARAM(0),
            );
        }
    });
}

/// Refreshes `open_windows` via `EnumWindows` OUTSIDE `APP_STATE.lock()` when `@` window
/// switcher mode is active in either Start Menu search or Spotlight.
fn maybe_refresh_open_windows_unlocked(hwnd: HWND) {
    let needs_enum = {
        let guard = APP_STATE.lock();
        guard
            .as_ref()
            .map(|s| is_search_like(s.mode) && s.query.trim_start().starts_with('@'))
            .unwrap_or(false)
    };
    if !needs_enum {
        return;
    }
    let wins = palette_win::enumerate_open_windows(hwnd.0 as isize);
    let is_spotlight = {
        let mut guard = APP_STATE.lock();
        if let Some(state) = guard.as_mut() {
            state.open_windows = wins;
            if is_search_like(state.mode) && state.query.trim_start().starts_with('@') {
                refresh_search_results(state);
                state.mode == PanelMode::Spotlight
            } else {
                false
            }
        } else {
            false
        }
    };
    if is_spotlight {
        sync_spotlight_height_unlocked(hwnd);
    }
}

fn read_windows_taskbar_alignment() -> Option<StartMenuAlign> {
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD,
    };
    let subkey_w = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced");
    let val_w = to_wide("TaskbarAl");
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return None;
        }
        let mut ty = REG_DWORD;
        let mut data: u32 = 0;
        let mut sz: u32 = size_of::<u32>() as u32;
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut ty),
            Some(&mut data as *mut u32 as *mut u8),
            Some(&mut sz),
        )
        .is_ok()
            && ty == REG_DWORD
            && sz == size_of::<u32>() as u32;
        let _ = RegCloseKey(hkey);
        if !ok {
            return None;
        }
        match data {
            0 => Some(StartMenuAlign::Left),
            1 => Some(StartMenuAlign::Center),
            _ => None,
        }
    }
}

fn resolve_start_menu_anchor() -> (StartMenuAlign, StartMenuEdge, i32) {
    let (cfg_align, cfg_edge, cfg_h) = std::fs::read_to_string(taskbar_config_path())
        .map(|raw| parse_taskbar_anchor_toml(&raw))
        .unwrap_or((None, None, None));
    let default_align = if win_lite_core::win_util::is_windows_11() {
        StartMenuAlign::Center
    } else {
        StartMenuAlign::Left
    };
    let align = cfg_align
        .or_else(read_windows_taskbar_alignment)
        .unwrap_or(default_align);
    let edge = cfg_edge.unwrap_or(StartMenuEdge::Bottom);
    let bar_h_dip = cfg_h.unwrap_or(48);
    (align, edge, bar_h_dip)
}

unsafe fn find_visible_taskbar_on_monitor(monitor: HMONITOR) -> Option<RECT> {
    for cls in ["RustTaskbarClass", "RustTaskbarSecondaryClass"] {
        let cls_w = to_wide(cls);
        let mut prev = HWND::default();
        for _ in 0..16 {
            match FindWindowExW(None, prev, PCWSTR(cls_w.as_ptr()), PCWSTR::null()) {
                Ok(h) if !h.0.is_null() => {
                    prev = h;
                    if !IsWindowVisible(h).as_bool() {
                        continue;
                    }
                    if MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) != monitor {
                        continue;
                    }
                    let mut rc = RECT::default();
                    if GetWindowRect(h, &mut rc).is_ok()
                        && rc.right > rc.left
                        && rc.bottom > rc.top
                    {
                        return Some(rc);
                    }
                }
                _ => break,
            }
        }
    }
    None
}

unsafe fn anchor_above_taskbar(win_w: i32, win_h: i32, scale: f32) -> (i32, i32, i32, i32) {
    let mut pt = POINT { x: 0, y: 0 };
    let _ = GetCursorPos(&mut pt);
    let monitor = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(monitor, &mut mi).as_bool() {
        let mon = mi.rcMonitor;
        let work = mi.rcWork;
        let (align, mut edge, bar_h_dip) = resolve_start_menu_anchor();
        let mut safe_top = work.top;
        let mut safe_bottom = work.bottom;

        if let Some(tb_rc) = find_visible_taskbar_on_monitor(monitor) {
            let mon_mid = (mon.top + mon.bottom) / 2;
            if tb_rc.bottom <= mon_mid {
                edge = StartMenuEdge::Top;
                safe_top = safe_top.max(tb_rc.bottom);
            } else if tb_rc.top >= mon_mid {
                edge = StartMenuEdge::Bottom;
                safe_bottom = safe_bottom.min(tb_rc.top);
            }
        } else {
            let fallback_bar_h = px(bar_h_dip, scale);
            if edge == StartMenuEdge::Top && safe_top <= mon.top {
                safe_top = mon.top + fallback_bar_h;
            } else if edge == StartMenuEdge::Bottom && safe_bottom >= mon.bottom {
                safe_bottom = mon.bottom - fallback_bar_h;
            }
        }

        return compute_start_menu_rect(
            work.left,
            safe_top,
            work.right,
            safe_bottom,
            win_w,
            win_h,
            px(360, scale),
            px(12, scale),
            align,
            edge,
        );
    }
    (260, 120, win_w, win_h)
}

fn spotlight_logical_height(query_empty: bool, result_count: usize) -> i32 {
    if query_empty {
        return SPOTLIGHT_BAR_H;
    }
    if result_count == 0 {
        return SPOTLIGHT_BAR_H + 54;
    }
    let rows = result_count.min(SPOTLIGHT_MAX_ROWS) as i32;
    SPOTLIGHT_BAR_H + 10 + rows * SPOTLIGHT_ROW_H + 8 + SPOTLIGHT_FOOTER_H
}

unsafe fn anchor_spotlight_top_center(win_w: i32, scale: f32) -> (i32, i32) {
    let mut pt = POINT { x: 0, y: 0 };
    let _ = GetCursorPos(&mut pt);
    let monitor = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(monitor, &mut mi).as_bool() {
        let work = mi.rcWork;
        let mw = work.right - work.left;
        let mh = work.bottom - work.top;
        let x = work.left + (mw - win_w) / 2;
        let y = (work.top + ((mh as f32) * 0.20).round() as i32).max(work.top + px(24, scale));
        return (x, y);
    }
    (260, 140)
}

fn sync_spotlight_height_unlocked(hwnd: HWND) {
    let (is_spotlight, visible, query_empty, results_len, anchor) = {
        let guard = APP_STATE.lock();
        let Some(state) = guard.as_ref() else {
            return;
        };
        (
            state.mode == PanelMode::Spotlight,
            state.visible,
            state.query.trim().is_empty(),
            state.results.len(),
            state.spotlight_anchor,
        )
    };
    if !is_spotlight || !visible {
        return;
    }
    let scale = dpi_scale(hwnd);
    let w = px(SPOTLIGHT_W, scale);
    let h = px(spotlight_logical_height(query_empty, results_len), scale);
    let (x, y) = anchor.unwrap_or_else(|| unsafe { anchor_spotlight_top_center(w, scale) });
    set_cached_panel_rect(x, y, w, h);
    D2D.with(|cell| {
        if let Some(r) = cell.borrow_mut().as_mut() {
            let _ = r.resize(w as u32, h as u32);
        }
    });
    unsafe {
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);
    }
    apply_window_shape(hwnd, window_shape_for(PanelMode::Spotlight, query_empty, scale), w, h);
}

fn show_panel_unlocked(mode: PanelMode, preserve_scope: bool, from_start: bool) {
    let now = unsafe { GetTickCount64() };
    let hwnd = {
        let mut guard = APP_STATE.lock();
        let Some(state) = guard.as_mut() else {
            return;
        };
        if !state.visible
            && now.saturating_sub(state.last_hide_tick) < 260
            && !preserve_scope
            && mode != PanelMode::Spotlight
        {
            return;
        }
        cancel_pending_search(state);
        state.mode = mode;
        state.entered_search_from_start = from_start;
        state.search_filter = SearchFilter::All;
        state.edit_pins = false;
        state.start_scroll = 0;
        state.start_scroll_accum = 0.0;
        state.search_wheel_accum = 0;
        state.last_wheel_instant = None;
        state.dragging_scrollbar = false;
        state.pin_drag_candidate = None;
        state.pin_dragging = None;
        state.all_apps_drag_candidate = None;
        state.all_apps_dragging = None;
        state.renaming_folder = None;
        state.context_folder_id = None;
        if !preserve_scope {
            state.scope_dir = None;
        }
        state.query.clear();
        state.cursor_chars = 0;
        state.selected_idx = 0;
        state.hover_idx = None;
        state.visible = true;
        state.last_show_tick = now;
        if mode == PanelMode::Search {
            refresh_search_results(state);
        } else {
            state.results.clear();
        }
        state.hwnd()
    };

    let scale = dpi_scale(hwnd);
    let (w, h, x, y) = if mode == PanelMode::Spotlight {
        let w = px(SPOTLIGHT_W, scale);
        let h = px(SPOTLIGHT_BAR_H, scale);
        let (x, y) = unsafe { anchor_spotlight_top_center(w, scale) };
        let mut guard = APP_STATE.lock();
        if let Some(state) = guard.as_mut() {
            state.spotlight_anchor = Some((x, y));
        }
        (w, h, x, y)
    } else {
        let desired_w = px(PANEL_W, scale);
        let desired_h = px(PANEL_H, scale);
        let (x, y, w, h) = unsafe { anchor_above_taskbar(desired_w, desired_h, scale) };
        let mut guard = APP_STATE.lock();
        if let Some(state) = guard.as_mut() {
            state.spotlight_anchor = None;
        }
        (w, h, x, y)
    };

    set_cached_panel_rect(x, y, w, h);
    PANEL_VISIBLE.store(true, Ordering::SeqCst);
    D2D.with(|cell| {
        if let Some(r) = cell.borrow_mut().as_mut() {
            let _ = r.resize(w as u32, h as u32);
        }
    });
    unsafe {
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, SWP_SHOWWINDOW);
        apply_window_shape(hwnd, window_shape_for(mode, true, scale), w, h);
        let _ = ShowWindow(hwnd, SW_SHOW);
        force_foreground(hwnd);
        let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, false);
    }
    let settled_tick = unsafe { GetTickCount64() };
    let mut guard = APP_STATE.lock();
    if let Some(state) = guard.as_mut() {
        state.last_show_tick = settled_tick;
    }
}

fn hide_panel_unlocked() {
    PANEL_VISIBLE.store(false, Ordering::SeqCst);
    let (hwnd, release_cap) = {
        let mut guard = APP_STATE.lock();
        let Some(state) = guard.as_mut() else {
            return;
        };
        if !state.visible {
            return;
        }
        let had_cap = state.dragging_scrollbar
            || state.pin_dragging.is_some()
            || state.all_apps_dragging.is_some();
        cancel_pending_search(state);
        state.visible = false;
        state.edit_pins = false;
        state.spotlight_anchor = None;
        state.start_scroll = 0;
        state.start_scroll_accum = 0.0;
        state.search_wheel_accum = 0;
        state.last_wheel_instant = None;
        state.dragging_scrollbar = false;
        state.pin_drag_candidate = None;
        state.pin_dragging = None;
        state.all_apps_drag_candidate = None;
        state.all_apps_dragging = None;
        state.renaming_folder = None;
        state.context_folder_id = None;
        state.hover_idx = None;
        state.scope_dir = None;
        state.last_hide_tick = unsafe { GetTickCount64() };
        (state.hwnd(), had_cap)
    };
    if release_cap {
        unsafe {
            let _ = ReleaseCapture();
        }
    }
    D2D.with(|cell| {
        if let Some(r) = cell.borrow_mut().as_mut() {
            r.release_target();
        }
    });
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
    trim_working_set();
}

fn ctrl_down() -> bool {
    unsafe { (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 }
}

fn shift_down() -> bool {
    unsafe { (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 }
}

fn char_to_byte_idx(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(idx, _)| idx)
        .unwrap_or(s.len())
}

fn launch_and_hide_unlocked(entry: &IndexEntry, open_containing_folder: bool) {
    let (hwnd, custom_explorer) = {
        let mut guard = APP_STATE.lock();
        let Some(state) = guard.as_mut() else {
            return;
        };
        if !entry.mru_key.is_empty()
            && !matches!(
                entry.kind,
                EntryKind::Calc | EntryKind::Window | EntryKind::Clipboard
            )
        {
            let snapshot = {
                let mut idx = state.index.lock();
                idx.record_launch(&entry.mru_key);
                idx.mru_snapshot()
            };
            std::thread::spawn(move || save_mru(&snapshot));
        }
        (state.hwnd(), state.config.resolved_file_explorer())
    };
    hide_panel_unlocked();
    launch_entry_async(hwnd, entry.clone(), open_containing_folder, custom_explorer);
}

fn launch_entry_elevated_and_hide_unlocked(entry: &IndexEntry) {
    let hwnd = {
        let mut guard = APP_STATE.lock();
        let Some(state) = guard.as_mut() else {
            return;
        };
        if !entry.mru_key.is_empty()
            && !matches!(
                entry.kind,
                EntryKind::Calc | EntryKind::Window | EntryKind::Clipboard
            )
        {
            let snapshot = {
                let mut idx = state.index.lock();
                idx.record_launch(&entry.mru_key);
                idx.mru_snapshot()
            };
            std::thread::spawn(move || save_mru(&snapshot));
        }
        state.hwnd()
    };
    hide_panel_unlocked();
    launch_entry_elevated_async(hwnd, entry.clone());
}

fn is_pinned(pinned_names: &[String], name: &str) -> bool {
    pinned_names.iter().any(|p| pin_matches(p, name))
}

fn resolve_pinned_apps(state: &AppState) -> Vec<IndexEntry> {
    let idx = state.index.lock();
    let all = idx.entries_slice();

    let mut chosen: Vec<IndexEntry> = Vec::with_capacity(state.pinned_names.len());
    let mut used_names: HashSet<String> = HashSet::new();

    for pin_name in &state.pinned_names {
        let p_low = pin_name.to_ascii_lowercase();
        let found = all
            .iter()
            .filter(|e| {
                matches!(e.kind, EntryKind::App | EntryKind::UwpApp)
                    || (e.kind == EntryKind::Action && e.launch_target.starts_with("ms-settings:"))
            })
            .find(|e| e.name_lower == p_low)
            .or_else(|| {
                if pin_name.len() >= 3 {
                    all.iter()
                        .filter(|e| {
                            matches!(e.kind, EntryKind::App | EntryKind::UwpApp)
                                || (e.kind == EntryKind::Action
                                    && e.launch_target.starts_with("ms-settings:"))
                        })
                        .find(|e| e.name_lower.contains(&p_low))
                } else {
                    None
                }
            });
        if let Some(entry) = found {
            if used_names.insert(entry.name_lower.clone()) {
                chosen.push(entry.clone());
            }
        }
    }
    chosen
}

fn sync_resolved_pin_names(state: &mut AppState) {
    let resolved = resolve_pinned_apps(state);
    state.pinned_names = resolved.into_iter().map(|e| e.name).collect();
}

fn save_pins_async(state: &AppState) {
    let copy = state.pinned_names.clone();
    std::thread::spawn(move || save_pinned(&copy));
}

fn save_app_folders_async(state: &AppState) {
    let copy = state.app_folders.clone();
    std::thread::spawn(move || save_app_folders(&copy));
}

fn commit_renaming_folder(state: &mut AppState) -> bool {
    let Some((fid, draft)) = state.renaming_folder.take() else {
        return false;
    };
    if rename_app_folder(&mut state.app_folders, &fid, &draft) {
        save_app_folders_async(state);
    }
    true
}

fn toggle_pin(state: &mut AppState, name: &str) {
    sync_resolved_pin_names(state);
    if !remove_pin(&mut state.pinned_names, name) {
        state.pinned_names.push(name.to_string());
    }
    save_pins_async(state);
}

enum AllAppsRow {
    FolderHeader {
        id: String,
        name: String,
        app_count: usize,
        preview_apps: Vec<IndexEntry>,
        expanded: bool,
    },
    FolderApp {
        entry: IndexEntry,
    },
    FolderEmptyHint,
    LetterHeader(char),
    AppRow(IndexEntry),
}

fn all_apps_row_height(row: &AllAppsRow, scale: f32) -> f32 {
    match row {
        AllAppsRow::FolderHeader { .. } => pxf(44.0, scale),
        AllAppsRow::FolderApp { .. } => pxf(36.0, scale),
        AllAppsRow::FolderEmptyHint => pxf(28.0, scale),
        AllAppsRow::LetterHeader(_) => pxf(26.0, scale),
        AllAppsRow::AppRow(_) => pxf(36.0, scale),
    }
}

fn resolve_all_apps_rows(state: &AppState) -> (Vec<AllAppsRow>, usize) {
    let idx = state.index.lock();
    let mut hidden_count = 0usize;
    let mut apps: Vec<IndexEntry> = Vec::new();
    for e in idx.entries_slice() {
        if !matches!(e.kind, EntryKind::App | EntryKind::UwpApp) {
            continue;
        }
        let secondary = is_secondary_app(e);
        if secondary {
            hidden_count += 1;
        }
        if state.show_hidden_apps || !secondary {
            apps.push(e.clone());
        }
    }
    drop(idx);
    apps.sort_by(|a, b| a.name_lower.cmp(&b.name_lower));

    let mut by_lower: HashMap<String, IndexEntry> = HashMap::with_capacity(apps.len());
    for app in &apps {
        by_lower
            .entry(app.name_lower.clone())
            .or_insert_with(|| app.clone());
    }

    let mut rows = Vec::new();
    let mut foldered_names: HashSet<String> = HashSet::new();
    for folder in &state.app_folders {
        let mut child_entries = Vec::new();
        for app_name in &folder.apps {
            let low = app_name.to_ascii_lowercase();
            if let Some(entry) = by_lower.get(&low) {
                if foldered_names.insert(low) {
                    child_entries.push(entry.clone());
                }
            }
        }
        let expanded = state.expanded_folders.contains(&folder.id);
        let preview_apps: Vec<IndexEntry> = child_entries.iter().take(4).cloned().collect();
        rows.push(AllAppsRow::FolderHeader {
            id: folder.id.clone(),
            name: folder.name.clone(),
            app_count: child_entries.len(),
            preview_apps,
            expanded,
        });
        if expanded {
            if child_entries.is_empty() {
                rows.push(AllAppsRow::FolderEmptyHint);
            } else {
                for entry in child_entries {
                    rows.push(AllAppsRow::FolderApp { entry });
                }
            }
        }
    }

    let mut groups: BTreeMap<char, Vec<IndexEntry>> = BTreeMap::new();
    for app in apps {
        if foldered_names.contains(&app.name_lower) {
            continue;
        }
        let ch = app
            .name
            .chars()
            .next()
            .map(|c| c.to_ascii_uppercase())
            .filter(|c| c.is_ascii_alphabetic())
            .unwrap_or('#');
        groups.entry(ch).or_default().push(app);
    }

    for (letter, list) in groups {
        rows.push(AllAppsRow::LetterHeader(letter));
        for app in list {
            rows.push(AllAppsRow::AppRow(app));
        }
    }
    (rows, hidden_count)
}

fn trigger_persist_and_guardian(
    freeze_search: bool,
    freeze_start: bool,
    persist: bool,
    custom_exp: Option<String>,
) {
    std::thread::spawn(move || {
        if persist {
            ensure_persistent_settings(true, custom_exp.as_deref());
        }
        if freeze_search {
            let _ = guardian::enforce(freeze_start);
        }
    });
}

fn slot_index_at_point(slots: &[(usize, RECT)], x: i32, y: i32) -> Option<usize> {
    for (idx, rc) in slots {
        if x >= rc.left && x < rc.right && y >= rc.top && y < rc.bottom {
            return Some(*idx);
        }
    }
    None
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_SIZE => {
            let w = (lparam.0 & 0xFFFF) as u32;
            let h = ((lparam.0 >> 16) & 0xFFFF) as u32;
            if w > 0 && h > 0 {
                D2D.with(|cell| {
                    if let Some(r) = cell.borrow_mut().as_mut() {
                        let _ = r.resize(w, h);
                    }
                });
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let suggested = &*(lparam.0 as *const RECT);
            let w = suggested.right - suggested.left;
            let h = suggested.bottom - suggested.top;
            let _ = SetWindowPos(
                hwnd,
                None,
                suggested.left,
                suggested.top,
                w,
                h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            let (visible, mode, query_empty) = {
                let guard = APP_STATE.lock();
                guard
                    .as_ref()
                    .map(|s| (s.visible, s.mode, s.query.trim().is_empty()))
                    .unwrap_or((false, PanelMode::Start, true))
            };
            if visible {
                apply_window_shape(hwnd, window_shape_for(mode, query_empty, dpi_scale(hwnd)), w, h);
            }
            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            std::thread::spawn(refresh_start_rect_cache);
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            let section = read_lparam_wide(lparam);
            if is_theme_setting_change(section.as_deref()) {
                sync_live_theme(hwnd, None);
            }
            LRESULT(0)
        }
        WM_DWMCOLORIZATIONCOLORCHANGED => {
            sync_live_theme(hwnd, Some(wparam.0 as u32));
            LRESULT(0)
        }
        WM_THEMECHANGED => {
            sync_live_theme(hwnd, None);
            LRESULT(0)
        }
        WM_TIMER => {
            let tid = wparam.0;
            if tid == TIMER_SEARCH {
                start_due_search(hwnd);
                return LRESULT(0);
            }
            if tid == TIMER_INIT_GUARD {
                let _ = KillTimer(hwnd, TIMER_INIT_GUARD);
            }
            if tid == TIMER_INIT_GUARD || tid == TIMER_GUARDIAN {
                let (freeze_search, freeze_start, persist, custom_exp) = {
                    let guard = APP_STATE.lock();
                    guard
                        .as_ref()
                        .map(|s| {
                            (
                                s.config.freeze_windows_search,
                                s.config.intercept_win_key,
                                s.config.persist_settings,
                                s.config.resolved_file_explorer(),
                            )
                        })
                        .unwrap_or((false, false, false, None))
                };
                if freeze_search || persist {
                    trigger_persist_and_guardian(freeze_search, freeze_start, persist, custom_exp);
                }
            }
            LRESULT(0)
        }
        WM_APP_SEARCH_READY => {
            let completion = SEARCH_COMPLETION.lock().take();
            let Some(completion) = completion else {
                return LRESULT(0);
            };
            let (repaint, spotlight, action, entry) = {
                let mut guard = APP_STATE.lock();
                if let Some(state) = guard.as_mut() {
                    state.indexed_count = completion.indexed_count;
                    if state.search_debounce.complete(completion.generation)
                        && state.visible
                        && is_search_like(state.mode)
                    {
                        apply_search_results(state, completion.results);
                        let action = state.pending_search_action.take();
                        let entry = state.results.get(state.selected_idx).map(|r| r.entry.clone());
                        (true, state.mode == PanelMode::Spotlight, action, entry)
                    } else {
                        (false, false, None, None)
                    }
                } else {
                    (false, false, None, None)
                }
            };
            if let (Some(action), Some(entry)) = (action, entry) {
                match action {
                    PendingSearchAction::Launch { ctrl, shift } => {
                        if ctrl && shift && can_run_as_admin(&entry) {
                            launch_entry_elevated_and_hide_unlocked(&entry);
                        } else {
                            launch_and_hide_unlocked(&entry, ctrl);
                        }
                    }
                    PendingSearchAction::Copy => {
                        copy_to_clipboard(hwnd, &entry.launch_target);
                        hide_panel_unlocked();
                    }
                }
            } else if repaint {
                if spotlight {
                    sync_spotlight_height_unlocked(hwnd);
                }
                let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, false);
            }
            start_due_search(hwnd);
            LRESULT(0)
        }
        WM_APP_ICON_READY => {
            let is_vis = {
                let guard = APP_STATE.lock();
                guard.as_ref().map(|s| s.visible).unwrap_or(false)
            };
            if is_vis {
                let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_HOTKEY => {
            if wparam.0 as i32 == HOTKEY_ID {
                let should_hide = {
                    let guard = APP_STATE.lock();
                    guard
                        .as_ref()
                        .map(|s| s.visible && s.mode == PanelMode::Spotlight && s.scope_dir.is_none())
                        .unwrap_or(false)
                };
                if should_hide {
                    hide_panel_unlocked();
                } else {
                    show_panel_unlocked(PanelMode::Spotlight, false, false);
                }
            }
            LRESULT(0)
        }
        WM_APP_HIDE => {
            hide_panel_unlocked();
            LRESULT(0)
        }
        WM_APP_SHOW => {
            let (should_hide, keep_scope) = {
                let guard = APP_STATE.lock();
                if let Some(s) = guard.as_ref() {
                    let ks = s.scope_dir.is_some();
                    (s.visible && s.mode == PanelMode::Search && !ks, ks)
                } else {
                    (false, false)
                }
            };
            if should_hide {
                hide_panel_unlocked();
            } else {
                show_panel_unlocked(PanelMode::Search, keep_scope, false);
            }
            LRESULT(0)
        }
        WM_APP_TOGGLE_START => {
            let now = GetTickCount64();
            let (is_vis, last_hide) = {
                let guard = APP_STATE.lock();
                guard
                    .as_ref()
                    .map(|s| (s.visible, s.last_hide_tick))
                    .unwrap_or((false, 0))
            };
            if is_vis {
                hide_panel_unlocked();
            } else if now.saturating_sub(last_hide) >= 260 {
                show_panel_unlocked(PanelMode::Start, false, false);
            }
            LRESULT(0)
        }
        WM_APP_OPEN_EXPLORER => {
            let custom = {
                let guard = APP_STATE.lock();
                guard
                    .as_ref()
                    .and_then(|s| s.config.resolved_file_explorer())
            };
            std::thread::spawn(move || {
                if let Some(exp) = custom {
                    shell_execute(HWND::default(), "open", &exp, None);
                } else {
                    shell_execute(HWND::default(), "open", "explorer.exe", None);
                }
            });
            LRESULT(0)
        }
        WM_COPYDATA => {
            let cds = &*(lparam.0 as *const COPYDATASTRUCT);
            if cds.dwData == COPYDATA_SHOW_DIR && !cds.lpData.is_null() && cds.cbData > 0 {
                let slice =
                    std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize);
                let dir_str = String::from_utf8_lossy(slice)
                    .trim_end_matches('\0')
                    .to_string();
                {
                    let mut guard = APP_STATE.lock();
                    if let Some(state) = guard.as_mut() {
                        state.scope_dir = if dir_str.is_empty() { None } else { Some(dir_str) };
                    }
                }
                let _ = PostMessageW(hwnd, WM_APP_SHOW_SPOTLIGHT, WPARAM(1), LPARAM(0));
            } else if cds.dwData == COPYDATA_SHOW_SPOTLIGHT {
                let _ = PostMessageW(hwnd, WM_APP_SHOW_SPOTLIGHT, WPARAM(0), LPARAM(0));
            }
            LRESULT(1)
        }
        WM_APP_SHOW_SPOTLIGHT => {
            show_panel_unlocked(PanelMode::Spotlight, wparam.0 != 0, false);
            LRESULT(0)
        }
        WM_APP_INDEX_READY => {
            let count = wparam.0;
            let now_unix = current_unix_secs();
            let (hotkey, visible, is_spotlight, tray_added, need_watchers, cfg_index, store_to_save) = {
                let mut guard = APP_STATE.lock();
                if let Some(state) = guard.as_mut() {
                    state.indexing = false;
                    state.indexed_count = count;
                    let app_entries: Vec<IndexEntry> = {
                        let idx = state.index.lock();
                        idx.entries_slice()
                            .iter()
                            .filter(|e| matches!(e.kind, EntryKind::App | EntryKind::UwpApp))
                            .cloned()
                            .collect()
                    };
                    let store_save = if state
                        .recently_installed
                        .sync_with_entries(&app_entries, now_unix)
                    {
                        Some(state.recently_installed.clone())
                    } else {
                        None
                    };
                    if state.visible
                        && (state.mode == PanelMode::Search
                            || (state.mode == PanelMode::Spotlight && !state.query.trim().is_empty()))
                    {
                        refresh_search_results(state);
                    }
                    let need_w = state.watchers.is_none();
                    let ci = if need_w {
                        Some((state.config.clone(), Arc::clone(&state.index)))
                    } else {
                        None
                    };
                    (
                        state.config.hotkey.clone(),
                        state.visible,
                        state.mode == PanelMode::Spotlight,
                        state.tray_added,
                        need_w,
                        ci,
                        store_save,
                    )
                } else {
                    ("Alt+Space".to_string(), false, false, false, false, None, None)
                }
            };
            if let Some(store) = store_to_save {
                std::thread::spawn(move || store.save());
            }
            if need_watchers {
                if let Some((cfg, idx)) = cfg_index {
                    let group = RootWatcherGroup::start(
                        hwnd,
                        WM_APP_CACHE_DELTA,
                        WM_APP_REINDEX_REQUEST,
                        cfg,
                        idx,
                    );
                    let mut guard = APP_STATE.lock();
                    if let Some(state) = guard.as_mut() {
                        if state.watchers.is_none() {
                            state.watchers = Some(group);
                        }
                    }
                }
            }
            if tray_added {
                update_tray_tooltip(hwnd, &format!("QuickSearch ({hotkey}) - {count} items"));
            }
            if visible {
                if is_spotlight {
                    sync_spotlight_height_unlocked(hwnd);
                }
                let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, false);
            }
            trim_working_set();
            LRESULT(0)
        }
        WM_APP_CACHE_DELTA => {
            let (should_repaint, is_spotlight) = {
                let mut guard = APP_STATE.lock();
                if let Some(state) = guard.as_mut() {
                    if let Some(idx) = state.index.try_lock() {
                        state.indexed_count = idx.len();
                    }
                    if state.visible
                        && (state.mode == PanelMode::Search
                            || (state.mode == PanelMode::Spotlight && !state.query.trim().is_empty()))
                    {
                        if !state.search_debounce.is_pending() {
                            refresh_search_results(state);
                        }
                        (true, state.mode == PanelMode::Spotlight)
                    } else {
                        (false, false)
                    }
                } else {
                    (false, false)
                }
            };
            if is_spotlight {
                sync_spotlight_height_unlocked(hwnd);
            }
            if should_repaint {
                let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_APP_REINDEX_REQUEST => {
            let mut guard = APP_STATE.lock();
            if let Some(state) = guard.as_mut() {
                if !state.indexing {
                    state.indexing = true;
                    spawn_background_reindex(
                        state.hwnd(),
                        state.config.clone(),
                        Arc::clone(&state.index),
                    );
                }
            }
            LRESULT(0)
        }
        WM_CLIPBOARDUPDATE => {
            if let Some(clip_txt) = paste_from_clipboard(hwnd) {
                let now = current_unix_secs();
                let (should_repaint, is_spotlight) = {
                    let mut guard = APP_STATE.lock();
                    if let Some(state) = guard.as_mut() {
                        let added = state.clipboard.push(clip_txt, now);
                        if added
                            && state.visible
                            && is_search_like(state.mode)
                            && matches!(
                                parse_palette_mode(&state.query),
                                Some(PaletteMode::Clipboard(_))
                            )
                        {
                            refresh_search_results(state);
                            (true, state.mode == PanelMode::Spotlight)
                        } else {
                            (false, false)
                        }
                    } else {
                        (false, false)
                    }
                };
                if is_spotlight {
                    sync_spotlight_height_unlocked(hwnd);
                }
                if should_repaint {
                    let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE && !PANEL_MENU_OPEN.load(Ordering::SeqCst) {
                let elapsed = {
                    let guard = APP_STATE.lock();
                    let last = guard.as_ref().map(|s| s.last_show_tick).unwrap_or(0);
                    GetTickCount64().saturating_sub(last)
                };
                if elapsed >= 250 {
                    hide_panel_unlocked();
                }
            }
            LRESULT(0)
        }
        WM_CHAR => {
            let code = wparam.0 as u32;
            let mut needs_repaint = false;
            let mut sync_spotlight = false;
            {
                let mut guard = APP_STATE.lock();
                if let Some(state) = guard.as_mut() {
                    if state.mode == PanelMode::Start && state.renaming_folder.is_some() {
                        if code >= 0x20 {
                            if let Some(ch) = char::from_u32(code) {
                                if !ch.is_control() {
                                    if let Some((_, ref mut draft)) = state.renaming_folder {
                                        if draft.chars().count() < 40 {
                                            draft.push(ch);
                                            needs_repaint = true;
                                        }
                                    }
                                }
                            }
                        }
                    } else if code == 0x08 {
                        if is_search_like(state.mode) {
                            if state.cursor_chars > 0 {
                                let end = char_to_byte_idx(&state.query, state.cursor_chars);
                                let start = char_to_byte_idx(&state.query, state.cursor_chars - 1);
                                state.query.replace_range(start..end, "");
                                state.cursor_chars -= 1;
                                state.selected_idx = 0;
                                refresh_search_results(state);
                                if state.mode == PanelMode::Search
                                    && state.query.is_empty()
                                    && state.entered_search_from_start
                                    && state.scope_dir.is_none()
                                {
                                    cancel_pending_search(state);
                                    state.mode = PanelMode::Start;
                                }
                                sync_spotlight = state.mode == PanelMode::Spotlight;
                                needs_repaint = true;
                            } else if state.scope_dir.is_some() {
                                state.scope_dir = None;
                                refresh_search_results(state);
                                sync_spotlight = state.mode == PanelMode::Spotlight;
                                needs_repaint = true;
                            } else if state.mode == PanelMode::Search && state.entered_search_from_start {
                                cancel_pending_search(state);
                                state.mode = PanelMode::Start;
                                needs_repaint = true;
                            }
                        }
                    } else if code == 0x7F {
                        if is_search_like(state.mode) && state.cursor_chars > 0 {
                            let end = char_to_byte_idx(&state.query, state.cursor_chars);
                            let prefix = &state.query[..end];
                            let trimmed_end = prefix.trim_end().len();
                            let word_start = prefix[..trimmed_end]
                                .rfind(|c: char| c.is_whitespace() || c == '\\' || c == '/')
                                .map(|i| i + 1)
                                .unwrap_or(0);
                            state.query.replace_range(word_start..end, "");
                            state.cursor_chars = state.query[..word_start].chars().count();
                            state.selected_idx = 0;
                            refresh_search_results(state);
                            sync_spotlight = state.mode == PanelMode::Spotlight;
                            needs_repaint = true;
                        }
                    } else if code >= 0x20 {
                        if let Some(ch) = char::from_u32(code) {
                            if !ch.is_control() {
                                if state.mode == PanelMode::Start {
                                    state.mode = PanelMode::Search;
                                    state.entered_search_from_start = true;
                                    state.edit_pins = false;
                                    state.query.clear();
                                    state.cursor_chars = 0;
                                }
                                let idx = char_to_byte_idx(&state.query, state.cursor_chars);
                                state.query.insert(idx, ch);
                                state.cursor_chars += 1;
                                state.selected_idx = 0;
                                refresh_search_results(state);
                                sync_spotlight = state.mode == PanelMode::Spotlight;
                                needs_repaint = true;
                            }
                        }
                    }
                }
            }
            if needs_repaint {
                maybe_refresh_open_windows_unlocked(hwnd);
            }
            if sync_spotlight {
                sync_spotlight_height_unlocked(hwnd);
            }
            if needs_repaint {
                let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            let is_ctrl = ctrl_down();
            let is_shift = shift_down();
            let scale = dpi_scale(hwnd);
            let mut should_hide = false;
            let mut should_repaint = false;
            let mut sync_spotlight = false;
            let mut launch_target: Option<IndexEntry> = None;
            let mut launch_elevated = false;
            let mut copy_target: Option<String> = None;
            let mut save_clip_pins: Option<Vec<String>> = None;
            let mut pasted_text: Option<String> = None;

            if is_ctrl && vk == b'V' as u16 {
                pasted_text = paste_from_clipboard(hwnd);
            }

            {
                let mut guard = APP_STATE.lock();
                if let Some(state) = guard.as_mut() {
                    if state.mode == PanelMode::Start && state.renaming_folder.is_some() {
                        match vk {
                            x if x == VK_RETURN.0 => {
                                commit_renaming_folder(state);
                                should_repaint = true;
                            }
                            x if x == VK_ESCAPE.0 => {
                                state.renaming_folder = None;
                                should_repaint = true;
                            }
                            x if x == VK_BACK.0 => {
                                if let Some((_, ref mut draft)) = state.renaming_folder {
                                    draft.pop();
                                }
                                should_repaint = true;
                            }
                            x if is_ctrl && x == b'V' as u16 => {
                                if let Some(pasted) = pasted_text.take() {
                                    if let Some((_, ref mut draft)) = state.renaming_folder {
                                        for ch in pasted.chars() {
                                            if !ch.is_control() && draft.chars().count() < 40 {
                                                draft.push(ch);
                                            }
                                        }
                                        should_repaint = true;
                                    }
                                }
                            }
                            _ => {}
                        }
                    } else {
                    match vk {
                        x if x == VK_ESCAPE.0 => {
                            if state.mode == PanelMode::Start && state.edit_pins {
                                state.edit_pins = false;
                                should_repaint = true;
                            } else {
                                should_hide = true;
                            }
                        }
                        x if x == VK_RETURN.0 => {
                            if is_search_like(state.mode) {
                                if state.search_debounce.is_pending() {
                                    flush_search_action(state, PendingSearchAction::Launch {
                                        ctrl: is_ctrl,
                                        shift: is_shift,
                                    });
                                } else if let Some(entry) =
                                    state.results.get(state.selected_idx).map(|r| r.entry.clone())
                                {
                                    launch_elevated =
                                        is_ctrl && is_shift && can_run_as_admin(&entry);
                                    launch_target = Some(entry);
                                }
                            }
                        }
                        x if x == VK_TAB.0 => {
                            if is_search_like(state.mode) {
                                if state.search_debounce.is_pending() {
                                    flush_search_action(state, PendingSearchAction::Copy);
                                } else {
                                    copy_target = state
                                        .results
                                        .get(state.selected_idx)
                                        .map(|r| r.entry.launch_target.clone());
                                }
                            }
                        }
                        x if state.mode == PanelMode::Start
                            && (x == VK_DOWN.0 || x == VK_UP.0 || x == VK_NEXT.0 || x == VK_PRIOR.0 || x == VK_HOME.0 || x == VK_END.0) =>
                        {
                            let max_scroll = (state.start_total_h - state.start_view_h).max(0);
                            let page = (state.start_view_h / 2).max(100);
                            let step = px(56, scale);
                            state.start_scroll = match x {
                                k if k == VK_DOWN.0 => (state.start_scroll + step).min(max_scroll),
                                k if k == VK_UP.0 => (state.start_scroll - step).max(0),
                                k if k == VK_NEXT.0 => (state.start_scroll + page).min(max_scroll),
                                k if k == VK_PRIOR.0 => (state.start_scroll - page).max(0),
                                k if k == VK_HOME.0 => 0,
                                _ => max_scroll,
                            };
                            should_repaint = true;
                        }
                        x if x == VK_DOWN.0 || (is_ctrl && x == b'N' as u16) => {
                            if is_search_like(state.mode) && !state.results.is_empty() {
                                state.selected_idx = (state.selected_idx + 1) % state.results.len();
                                should_repaint = true;
                            }
                        }
                        x if x == VK_UP.0 || (is_ctrl && x == b'P' as u16) => {
                            if is_ctrl
                                && x == b'P' as u16
                                && is_search_like(state.mode)
                                && state
                                    .results
                                    .get(state.selected_idx)
                                    .map(|r| r.entry.kind == EntryKind::Clipboard)
                                    .unwrap_or(false)
                            {
                                let target = state.results[state.selected_idx]
                                    .entry
                                    .launch_target
                                    .clone();
                                if state.clipboard.toggle_pin(&target).is_some() {
                                    save_clip_pins = Some(state.clipboard.pinned_texts());
                                    refresh_search_results(state);
                                    should_repaint = true;
                                }
                            } else if is_search_like(state.mode) && !state.results.is_empty() {
                                state.selected_idx = if state.selected_idx == 0 {
                                    state.results.len() - 1
                                } else {
                                    state.selected_idx - 1
                                };
                                should_repaint = true;
                            }
                        }
                        x if x == VK_LEFT.0 && is_search_like(state.mode) => {
                            if state.cursor_chars > 0 {
                                state.cursor_chars -= 1;
                                should_repaint = true;
                            }
                        }
                        x if x == VK_RIGHT.0 && is_search_like(state.mode) => {
                            let total = state.query.chars().count();
                            if state.cursor_chars < total {
                                state.cursor_chars += 1;
                                should_repaint = true;
                            }
                        }
                        x if x == VK_HOME.0 && is_search_like(state.mode) => {
                            state.cursor_chars = 0;
                            should_repaint = true;
                        }
                        x if x == VK_END.0 && is_search_like(state.mode) => {
                            state.cursor_chars = state.query.chars().count();
                            should_repaint = true;
                        }
                        x if x == VK_DELETE.0 && is_search_like(state.mode) => {
                            let selected_clip = state
                                .results
                                .get(state.selected_idx)
                                .filter(|r| r.entry.kind == EntryKind::Clipboard)
                                .map(|r| r.entry.launch_target.clone());
                            let total = state.query.chars().count();
                            let in_clip_mode =
                                matches!(parse_palette_mode(&state.query), Some(PaletteMode::Clipboard(_)));
                            if let (Some(clip_text), true) =
                                (selected_clip, in_clip_mode && state.cursor_chars == total)
                            {
                                if state.clipboard.remove(&clip_text) {
                                    save_clip_pins = Some(state.clipboard.pinned_texts());
                                    refresh_search_results(state);
                                    sync_spotlight = state.mode == PanelMode::Spotlight;
                                    should_repaint = true;
                                }
                            } else if state.cursor_chars < total {
                                let start = char_to_byte_idx(&state.query, state.cursor_chars);
                                let end = char_to_byte_idx(&state.query, state.cursor_chars + 1);
                                state.query.replace_range(start..end, "");
                                state.selected_idx = 0;
                                refresh_search_results(state);
                                sync_spotlight = state.mode == PanelMode::Spotlight;
                                should_repaint = true;
                            }
                        }
                        x if is_ctrl && x == b'A' as u16 && is_search_like(state.mode) => {
                            state.query.clear();
                            state.cursor_chars = 0;
                            state.selected_idx = 0;
                            refresh_search_results(state);
                            sync_spotlight = state.mode == PanelMode::Spotlight;
                            should_repaint = true;
                        }
                        x if is_ctrl && x == b'V' as u16 => {
                            if let Some(pasted) = pasted_text.take() {
                                let clean: String = pasted
                                    .chars()
                                    .filter(|c| *c != '\r' && *c != '\n')
                                    .collect();
                                if !clean.is_empty() {
                                    if state.mode == PanelMode::Start {
                                        state.mode = PanelMode::Search;
                                        state.entered_search_from_start = true;
                                        state.edit_pins = false;
                                        state.query.clear();
                                        state.cursor_chars = 0;
                                    }
                                    let idx = char_to_byte_idx(&state.query, state.cursor_chars);
                                    state.query.insert_str(idx, &clean);
                                    state.cursor_chars += clean.chars().count();
                                    state.selected_idx = 0;
                                    refresh_search_results(state);
                                    sync_spotlight = state.mode == PanelMode::Spotlight;
                                    should_repaint = true;
                                }
                            }
                        }
                        x if is_ctrl && x == b'R' as u16 => {
                            if !state.indexing {
                                state.indexing = true;
                                spawn_background_reindex(
                                    state.hwnd(),
                                    state.config.clone(),
                                    Arc::clone(&state.index),
                                );
                                should_repaint = true;
                            }
                        }
                        x if x == VK_BACK.0 => {}
                        _ => {}
                    }
                    }
                }
            }

            if let Some(pins) = save_clip_pins {
                std::thread::spawn(move || save_clipboard_pins(&pins));
            }
            if let Some(entry) = launch_target {
                if launch_elevated {
                    launch_entry_elevated_and_hide_unlocked(&entry);
                } else {
                    launch_and_hide_unlocked(&entry, is_ctrl);
                }
            } else if let Some(txt) = copy_target {
                copy_to_clipboard(hwnd, &txt);
                hide_panel_unlocked();
            } else if should_hide {
                hide_panel_unlocked();
            } else {
                if should_repaint {
                    maybe_refresh_open_windows_unlocked(hwnd);
                }
                if sync_spotlight {
                    sync_spotlight_height_unlocked(hwnd);
                }
                if should_repaint {
                    let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            TRACKING_MOUSE_LEAVE.with(|t| {
                if !*t.borrow() {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    if TrackMouseEvent(&mut tme).is_ok() {
                        *t.borrow_mut() = true;
                    }
                }
            });
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let lbtn_down = (wparam.0 & MK_LBUTTON_MASK) != 0;
            let mut need_capture = false;
            let changed = {
                let mut guard = APP_STATE.lock();
                if let Some(state) = guard.as_mut() {
                    if state.dragging_scrollbar {
                        let tr = state.scroll_track_rect;
                        let track_h = (tr.bottom - tr.top).max(1);
                        let ratio = ((y - tr.top) as f32 / track_h as f32).clamp(0.0, 1.0);
                        let max_scroll = (state.start_total_h - state.start_view_h).max(0);
                        let next_s = (ratio * max_scroll as f32).round() as i32;
                        if state.start_scroll != next_s {
                            state.start_scroll = next_s;
                            true
                        } else {
                            false
                        }
                    } else if let Some((_, ref mut px, ref mut py, _)) = state.pin_dragging {
                        *px = x;
                        *py = y;
                        true
                    } else if let Some((_, ref mut px, ref mut py)) = state.all_apps_dragging {
                        *px = x;
                        *py = y;
                        true
                    } else if lbtn_down {
                        if let Some((sx, sy, pin_idx, ref entry)) = state.pin_drag_candidate {
                            if (x - sx).abs().max((y - sy).abs()) >= 6 {
                                let name = entry.name.clone();
                                state.pin_drag_candidate = None;
                                state.pin_dragging = Some((pin_idx, x, y, name));
                                need_capture = true;
                                true
                            } else {
                                false
                            }
                        } else if let Some((sx, sy, ref entry)) = state.all_apps_drag_candidate {
                            if (x - sx).abs().max((y - sy).abs()) >= 6 {
                                let dragged = entry.clone();
                                state.all_apps_drag_candidate = None;
                                state.all_apps_dragging = Some((dragged, x, y));
                                need_capture = true;
                                true
                            } else {
                                false
                            }
                        } else {
                            let found = hit_test(&state.hitboxes, x, y);
                            if state.hover_idx != found {
                                state.hover_idx = found;
                                true
                            } else {
                                false
                            }
                        }
                    } else {
                        state.pin_drag_candidate = None;
                        state.all_apps_drag_candidate = None;
                        let found = hit_test(&state.hitboxes, x, y);
                        if state.hover_idx != found {
                            state.hover_idx = found;
                            true
                        } else {
                            false
                        }
                    }
                } else {
                    false
                }
            };
            if need_capture {
                let _ = SetCapture(hwnd);
            }
            if changed {
                let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            TRACKING_MOUSE_LEAVE.with(|t| *t.borrow_mut() = false);
            let changed = {
                let mut guard = APP_STATE.lock();
                if let Some(state) = guard.as_mut() {
                    if state.hover_idx.is_some() {
                        state.hover_idx = None;
                        true
                    } else {
                        false
                    }
                } else {
                    false
                }
            };
            if changed {
                let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            let changed = {
                let mut guard = APP_STATE.lock();
                if let Some(state) = guard.as_mut() {
                    let c = state.dragging_scrollbar
                        || state.pin_dragging.is_some()
                        || state.all_apps_dragging.is_some();
                    state.dragging_scrollbar = false;
                    state.pin_dragging = None;
                    state.pin_drag_candidate = None;
                    state.all_apps_dragging = None;
                    state.all_apps_drag_candidate = None;
                    c
                } else {
                    false
                }
            };
            if changed {
                let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            let scale = dpi_scale(hwnd);
            let now = Instant::now();
            let changed = {
                let mut guard = APP_STATE.lock();
                if let Some(state) = guard.as_mut() {
                    if let Some(prev) = state.last_wheel_instant {
                        if now.duration_since(prev).as_millis() > 300 {
                            state.start_scroll_accum = 0.0;
                            state.search_wheel_accum = 0;
                        }
                    }
                    state.last_wheel_instant = Some(now);

                    if state.mode == PanelMode::Start {
                        let max_scroll = (state.start_total_h - state.start_view_h).max(0);
                        let raw = -(delta as f32 / 120.0) * pxf(96.0, scale);
                        if (raw > 0.0 && state.start_scroll_accum < 0.0)
                            || (raw < 0.0 && state.start_scroll_accum > 0.0)
                        {
                            state.start_scroll_accum = 0.0;
                        }
                        state.start_scroll_accum += raw;
                        let step = state.start_scroll_accum.trunc() as i32;
                        state.start_scroll_accum -= step as f32;
                        let next_s = (state.start_scroll + step).clamp(0, max_scroll);
                        if next_s != state.start_scroll {
                            state.start_scroll = next_s;
                            true
                        } else {
                            false
                        }
                    } else if is_search_like(state.mode) && !state.results.is_empty() {
                        if (delta > 0 && state.search_wheel_accum < 0)
                            || (delta < 0 && state.search_wheel_accum > 0)
                        {
                            state.search_wheel_accum = 0;
                        }
                        state.search_wheel_accum += delta as i32;
                        let len = state.results.len();
                        let mut moved = false;
                        while state.search_wheel_accum <= -120 {
                            state.search_wheel_accum += 120;
                            state.selected_idx = (state.selected_idx + 1) % len;
                            moved = true;
                        }
                        while state.search_wheel_accum >= 120 {
                            state.search_wheel_accum -= 120;
                            state.selected_idx = if state.selected_idx == 0 {
                                len - 1
                            } else {
                                state.selected_idx - 1
                            };
                            moved = true;
                        }
                        moved
                    } else {
                        false
                    }
                } else {
                    false
                }
            };
            if changed {
                let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let is_ctrl = ctrl_down();
            let mut release_cap = false;
            let mut launch_entry: Option<IndexEntry> = None;
            let mut repaint = false;

            {
                let mut guard = APP_STATE.lock();
                if let Some(state) = guard.as_mut() {
                    if state.dragging_scrollbar {
                        state.dragging_scrollbar = false;
                        release_cap = true;
                        repaint = true;
                    } else if let Some((from_idx, _, _, _)) = state.pin_dragging.take() {
                        release_cap = true;
                        if let Some(to_idx) = slot_index_at_point(&state.pin_slot_rects, x, y) {
                            sync_resolved_pin_names(state);
                            if reorder_pins(&mut state.pinned_names, from_idx, to_idx) {
                                save_pins_async(state);
                            }
                        }
                        repaint = true;
                    } else if let Some((dragged_entry, _, _)) = state.all_apps_dragging.take() {
                        release_cap = true;
                        let hit_folder = state
                            .folder_drop_rects
                            .iter()
                            .find(|(_, rc)| {
                                x >= rc.left && x < rc.right && y >= rc.top && y < rc.bottom
                            })
                            .map(|(id, _)| id.clone());
                        if let Some(fid) = hit_folder {
                            if add_app_to_folder(&mut state.app_folders, &fid, &dragged_entry.name) {
                                save_app_folders_async(state);
                            }
                            state.expanded_folders.insert(fid);
                        } else {
                            let hit_app = state
                                .all_apps_drop_rects
                                .iter()
                                .find(|(other, rc)| {
                                    x >= rc.left
                                        && x < rc.right
                                        && y >= rc.top
                                        && y < rc.bottom
                                        && !other.name.eq_ignore_ascii_case(&dragged_entry.name)
                                })
                                .map(|(other, _)| other.clone());
                            if let Some(target_app) = hit_app {
                                let fid = create_app_folder(
                                    &mut state.app_folders,
                                    "",
                                    &[&target_app.name, &dragged_entry.name],
                                );
                                let init_name = state
                                    .app_folders
                                    .iter()
                                    .find(|f| f.id == fid)
                                    .map(|f| f.name.clone())
                                    .unwrap_or_else(|| "New folder".to_string());
                                state.expanded_folders.insert(fid.clone());
                                state.renaming_folder = Some((fid, init_name));
                                save_app_folders_async(state);
                            }
                        }
                        repaint = true;
                    } else if let Some((_, _, entry)) = state.all_apps_drag_candidate.take() {
                        launch_entry = Some(entry);
                    } else if let Some((_, _, _, entry)) = state.pin_drag_candidate.take() {
                        if !state.edit_pins {
                            launch_entry = Some(entry);
                        }
                    }
                }
            }

            if release_cap {
                let _ = ReleaseCapture();
            }
            if let Some(entry) = launch_entry {
                launch_and_hide_unlocked(&entry, is_ctrl);
            } else if repaint {
                let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let is_ctrl = ctrl_down();

            let mut show_power = false;
            let mut show_options = false;
            let mut should_repaint = false;
            let mut sync_spotlight = false;
            let mut should_hide = false;
            let mut set_cap = false;
            let mut launch_item: Option<(IndexEntry, bool)> = None;
            let mut launch_elevated_item: Option<IndexEntry> = None;
            let mut copy_str: Option<String> = None;

            {
                let mut guard = APP_STATE.lock();
                if let Some(state) = guard.as_mut() {
                    state.pin_drag_candidate = None;
                    state.all_apps_drag_candidate = None;
                    let clicked_action =
                        hit_test(&state.hitboxes, x, y).map(|idx| state.hitboxes[idx].action.clone());
                    let clicking_renaming_self = matches!(
                        (&state.renaming_folder, &clicked_action),
                        (Some((rid, _)), Some(HitAction::ToggleAppFolder(cid))) if rid == cid
                    );
                    if state.renaming_folder.is_some() && !clicking_renaming_self {
                        commit_renaming_folder(state);
                        should_repaint = true;
                    }
                    if let Some(action) = clicked_action {
                        match action {
                            HitAction::SearchPill => {
                                if state.mode == PanelMode::Start {
                                    state.mode = PanelMode::Search;
                                    state.entered_search_from_start = true;
                                    state.edit_pins = false;
                                    state.selected_idx = 0;
                                    refresh_search_results(state);
                                    should_repaint = true;
                                }
                            }
                            HitAction::ClearScope => {
                                state.scope_dir = None;
                                state.selected_idx = 0;
                                refresh_search_results(state);
                                sync_spotlight = state.mode == PanelMode::Spotlight;
                                should_repaint = true;
                            }
                            HitAction::ToggleEditPins => {
                                sync_resolved_pin_names(state);
                                state.edit_pins = !state.edit_pins;
                                should_repaint = true;
                            }
                            HitAction::ToggleHiddenApps => {
                                state.show_hidden_apps = !state.show_hidden_apps;
                                should_repaint = true;
                            }
                            HitAction::JumpToAllApps => {
                                let max_scroll = (state.start_total_h - state.start_view_h).max(0);
                                state.start_scroll = state.start_all_apps_y.clamp(0, max_scroll);
                                should_repaint = true;
                            }
                            HitAction::ScrollToTop => {
                                state.start_scroll = 0;
                                should_repaint = true;
                            }
                            HitAction::PinnedTile(pin_idx, entry) => {
                                state.pin_drag_candidate = Some((x, y, pin_idx, entry));
                            }
                            HitAction::UnpinApp(name) => {
                                sync_resolved_pin_names(state);
                                if remove_pin(&mut state.pinned_names, &name) {
                                    save_pins_async(state);
                                    should_repaint = true;
                                }
                            }
                            HitAction::TogglePinApp(name) => {
                                toggle_pin(state, &name);
                                should_repaint = true;
                            }
                            HitAction::StartScrollbarTrack => {
                                state.dragging_scrollbar = true;
                                set_cap = true;
                                let tr = state.scroll_track_rect;
                                let track_h = (tr.bottom - tr.top).max(1);
                                let ratio = ((y - tr.top) as f32 / track_h as f32).clamp(0.0, 1.0);
                                let max_scroll = (state.start_total_h - state.start_view_h).max(0);
                                state.start_scroll = (ratio * max_scroll as f32).round() as i32;
                                should_repaint = true;
                            }
                            HitAction::FilterTab(tab) => {
                                state.search_filter = tab;
                                state.selected_idx = 0;
                                refresh_search_results(state);
                                should_repaint = true;
                            }
                            HitAction::LaunchEntry(entry) => {
                                launch_item = Some((entry, is_ctrl));
                            }
                            HitAction::SelectSearchRow(row) => {
                                if state.selected_idx == row {
                                    if let Some(sel) = state.results.get(row) {
                                        launch_item = Some((sel.entry.clone(), is_ctrl));
                                    }
                                } else {
                                    state.selected_idx = row;
                                    should_repaint = true;
                                }
                            }
                            HitAction::PreviewOpen => {
                                if let Some(sel) = state.results.get(state.selected_idx) {
                                    launch_item = Some((sel.entry.clone(), false));
                                }
                            }
                            HitAction::PreviewRunAsAdmin => {
                                if let Some(sel) = state.results.get(state.selected_idx) {
                                    launch_elevated_item = Some(sel.entry.clone());
                                }
                            }
                            HitAction::PreviewOpenFolder => {
                                if let Some(sel) = state.results.get(state.selected_idx) {
                                    launch_item = Some((sel.entry.clone(), true));
                                }
                            }
                            HitAction::PreviewCopyPath => {
                                if let Some(sel) = state.results.get(state.selected_idx) {
                                    copy_str = Some(sel.entry.launch_target.clone());
                                    should_hide = true;
                                }
                            }
                            HitAction::PreviewPinToggle => {
                                if let Some(name) = state
                                    .results
                                    .get(state.selected_idx)
                                    .map(|r| r.entry.name.clone())
                                {
                                    toggle_pin(state, &name);
                                    should_repaint = true;
                                }
                            }
                            HitAction::OpenSettings => {
                                launch_item = Some((
                                    IndexEntry::new(
                                        "Windows Settings",
                                        "",
                                        "ms-settings:",
                                        EntryKind::Action,
                                    ),
                                    false,
                                ));
                            }
                            HitAction::OpenTaskManager => {
                                launch_item = Some((
                                    IndexEntry::new(
                                        "Task Manager",
                                        "",
                                        "taskmgr.exe",
                                        EntryKind::Action,
                                    ),
                                    false,
                                ));
                            }
                            HitAction::OptionsMenu => {
                                show_options = true;
                            }
                            HitAction::PowerButton => {
                                show_power = true;
                            }
                            HitAction::RecentlyInstalledArea => {}
                            HitAction::CreateAppFolder => {
                                let fid = create_app_folder(&mut state.app_folders, "", &[]);
                                let init_name = state
                                    .app_folders
                                    .iter()
                                    .find(|f| f.id == fid)
                                    .map(|f| f.name.clone())
                                    .unwrap_or_else(|| "New folder".to_string());
                                state.expanded_folders.insert(fid.clone());
                                state.renaming_folder = Some((fid, init_name));
                                save_app_folders_async(state);
                                should_repaint = true;
                            }
                            HitAction::ToggleAppFolder(id) => {
                                let is_renaming_this = matches!(
                                    &state.renaming_folder,
                                    Some((rid, _)) if rid == &id
                                );
                                if !is_renaming_this {
                                    if !state.expanded_folders.remove(&id) {
                                        state.expanded_folders.insert(id);
                                    }
                                    should_repaint = true;
                                }
                            }
                            HitAction::AllAppsRow(entry) => {
                                state.all_apps_drag_candidate = Some((x, y, entry));
                            }
                            HitAction::RemoveFromFolder(name) => {
                                if remove_app_from_folder(&mut state.app_folders, &name) {
                                    save_app_folders_async(state);
                                    should_repaint = true;
                                }
                            }
                        }
                    }
                }
            }

            if set_cap {
                let _ = SetCapture(hwnd);
            }
            if let Some(entry) = launch_elevated_item {
                launch_entry_elevated_and_hide_unlocked(&entry);
            } else if let Some((entry, open_dir)) = launch_item {
                launch_and_hide_unlocked(&entry, open_dir);
            } else if let Some(txt) = copy_str {
                copy_to_clipboard(hwnd, &txt);
                if should_hide {
                    hide_panel_unlocked();
                }
            } else if show_options {
                show_options_menu(hwnd, false);
            } else if show_power {
                show_power_menu(hwnd);
            } else {
                if should_repaint {
                    maybe_refresh_open_windows_unlocked(hwnd);
                }
                if sync_spotlight {
                    sync_spotlight_height_unlocked(hwnd);
                }
                if should_repaint {
                    let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let (target_info, recent_area, folder_menu) = {
                let mut guard = APP_STATE.lock();
                if let Some(state) = guard.as_mut() {
                    if let Some(idx) = hit_test(&state.hitboxes, x, y) {
                        let hb = &state.hitboxes[idx];
                        if let Some(fid) = hb.context_folder_id.clone() {
                            state.context_folder_id = Some(fid);
                            (None, false, true)
                        } else if let Some(entry) = hb.context_entry.clone() {
                            let is_clip = entry.kind == EntryKind::Clipboard;
                            let clip_pinned =
                                is_clip && state.clipboard.is_pinned(&entry.launch_target);
                            let can_run_admin = can_run_as_admin(&entry);
                            let pinned = is_pinned(&state.pinned_names, &entry.name);
                            let in_recent = hb.in_recently_installed;
                            let folder_opts = if matches!(entry.kind, EntryKind::App | EntryKind::UwpApp) {
                                let current_folder = folder_of_app(&state.app_folders, &entry.name)
                                    .map(|f| (f.id.clone(), f.name.clone()));
                                let cur_id = current_folder.as_ref().map(|(id, _)| id.as_str());
                                let others: Vec<(usize, String)> = state
                                    .app_folders
                                    .iter()
                                    .enumerate()
                                    .filter(|(_, f)| Some(f.id.as_str()) != cur_id)
                                    .take(12)
                                    .map(|(i, f)| (i, f.name.clone()))
                                    .collect();
                                Some((others, current_folder.map(|(_, n)| n)))
                            } else {
                                None
                            };
                            state.context_target = Some(entry);
                            (
                                Some((pinned, in_recent, folder_opts, is_clip, clip_pinned, can_run_admin)),
                                false,
                                false,
                            )
                        } else if matches!(hb.action, HitAction::RecentlyInstalledArea) {
                            (None, true, false)
                        } else {
                            (None, false, false)
                        }
                    } else {
                        (None, false, false)
                    }
                } else {
                    (None, false, false)
                }
            };
            if folder_menu {
                show_folder_context_menu(hwnd);
            } else if let Some((pinned, in_recent, folder_opts, is_clip, clip_pinned, can_run_admin)) =
                target_info
            {
                show_item_context_menu(
                    hwnd,
                    pinned,
                    in_recent,
                    folder_opts,
                    is_clip,
                    clip_pinned,
                    can_run_admin,
                );
            } else if recent_area {
                show_recently_installed_menu(hwnd);
            }
            LRESULT(0)
        }
        WM_APP_TRAY => {
            let sub_msg = (lparam.0 & 0xFFFF) as u32;
            if sub_msg == WM_LBUTTONUP {
                let is_vis = {
                    let guard = APP_STATE.lock();
                    guard.as_ref().map(|s| s.visible).unwrap_or(false)
                };
                if is_vis {
                    hide_panel_unlocked();
                } else {
                    show_panel_unlocked(PanelMode::Search, false, false);
                }
            } else if sub_msg == WM_RBUTTONUP {
                show_options_menu(hwnd, true);
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let cmd_id = wparam.0 & 0xFFFF;
            match cmd_id {
                MENU_START => show_panel_unlocked(PanelMode::Start, false, false),
                MENU_OPEN => show_panel_unlocked(PanelMode::Search, false, false),
                MENU_EXPLORER => {
                    hide_panel_unlocked();
                    let custom = {
                        let guard = APP_STATE.lock();
                        guard
                            .as_ref()
                            .and_then(|s| s.config.resolved_file_explorer())
                    };
                    std::thread::spawn(move || {
                        if let Some(exp) = custom {
                            shell_execute(HWND::default(), "open", &exp, None);
                        } else {
                            shell_execute(HWND::default(), "open", "explorer.exe", None);
                        }
                    });
                }
                MENU_DOWNLOADS | MENU_DOCUMENTS => {
                    let sub = if cmd_id == MENU_DOWNLOADS {
                        "Downloads"
                    } else {
                        "Documents"
                    };
                    if let Ok(profile) = std::env::var("USERPROFILE") {
                        let path = PathBuf::from(profile).join(sub).to_string_lossy().to_string();
                        launch_and_hide_unlocked(&IndexEntry::new(sub, "", path, EntryKind::Dir), false);
                    }
                }
                MENU_FREEZE_TOGGLE => {
                    let (new_val, freeze_start, cfg_copy) = {
                        let mut guard = APP_STATE.lock();
                        if let Some(state) = guard.as_mut() {
                            state.config.freeze_windows_search =
                                !state.config.freeze_windows_search;
                            (
                                state.config.freeze_windows_search,
                                state.config.intercept_win_key,
                                Some(state.config.clone()),
                            )
                        } else {
                            (false, false, None)
                        }
                    };
                    if let Some(c) = cfg_copy {
                        c.save();
                    }
                    if new_val {
                        let _ = SetTimer(hwnd, TIMER_GUARDIAN, 15_000, None);
                        std::thread::spawn(move || {
                            let _ = guardian::enforce(freeze_start);
                        });
                    } else {
                        std::thread::spawn(|| {
                            guardian::resume_all();
                        });
                    }
                }
                MENU_PERSIST_TOGGLE => {
                    let (new_val, cfg_copy, exp) = {
                        let mut guard = APP_STATE.lock();
                        if let Some(state) = guard.as_mut() {
                            state.config.persist_settings = !state.config.persist_settings;
                            let exp = state.config.resolved_file_explorer();
                            (state.config.persist_settings, Some(state.config.clone()), exp)
                        } else {
                            (false, None, None)
                        }
                    };
                    if let Some(c) = cfg_copy {
                        c.save();
                    }
                    if new_val {
                        std::thread::spawn(move || {
                            ensure_persistent_settings(true, exp.as_deref());
                        });
                    }
                }
                MENU_TRAY_TOGGLE => {
                    let (want_tray, hotkey, tray_icon_raw, count, was_added) = {
                        let mut guard = APP_STATE.lock();
                        if let Some(state) = guard.as_mut() {
                            let was = state.tray_added;
                            state.config.show_tray_icon = !state.config.show_tray_icon;
                            state.tray_added = state.config.show_tray_icon;
                            let cfg = state.config.clone();
                            std::thread::spawn(move || cfg.save());
                            (
                                state.config.show_tray_icon,
                                state.config.hotkey.clone(),
                                state.tray_icon_raw,
                                state.indexed_count,
                                was,
                            )
                        } else {
                            (false, String::new(), 0, 0, false)
                        }
                    };
                    if want_tray && !was_added && tray_icon_raw != 0 {
                        add_tray_icon(hwnd, &hotkey, HICON(tray_icon_raw as *mut _));
                        if count > 0 {
                            update_tray_tooltip(
                                hwnd,
                                &format!("QuickSearch ({hotkey}) - {count} items"),
                            );
                        }
                    } else if !want_tray && was_added {
                        remove_tray_icon(hwnd);
                    }
                }
                MENU_WINHOOK_TOGGLE => {
                    let mut install_kb = false;
                    let mut unhook_kb = 0isize;
                    {
                        let mut guard = APP_STATE.lock();
                        if let Some(state) = guard.as_mut() {
                            let enable = !any_win_hook_enabled(&state.config);
                            state.config.intercept_win_key = enable;
                            state.config.intercept_win_s = enable;
                            state.config.intercept_win_e = enable;
                            sync_hook_flags(&state.config);
                            state.config.save();
                            if enable {
                                if state.hook_raw == 0 {
                                    install_kb = true;
                                }
                            } else if state.hook_raw != 0 {
                                unhook_kb = state.hook_raw;
                                state.hook_raw = 0;
                            }
                        }
                    }
                    let hmod = module_handle();
                    let new_kb = if install_kb {
                        SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), hmod, 0)
                            .map(|h| h.0 as isize)
                            .unwrap_or(0)
                    } else {
                        0
                    };
                    if new_kb != 0 {
                        let mut guard = APP_STATE.lock();
                        if let Some(state) = guard.as_mut() {
                            state.hook_raw = new_kb;
                        }
                    }
                    if unhook_kb != 0 {
                        let _ = UnhookWindowsHookEx(HHOOK(unhook_kb as *mut _));
                    }
                }
                MENU_REINDEX => {
                    let mut guard = APP_STATE.lock();
                    if let Some(state) = guard.as_mut() {
                        if !state.indexing {
                            state.indexing = true;
                            spawn_background_reindex(
                                state.hwnd(),
                                state.config.clone(),
                                Arc::clone(&state.index),
                            );
                        }
                    }
                }
                MENU_CONFIG => {
                    let dir = Config::data_dir();
                    let _ = std::fs::create_dir_all(&dir);
                    std::thread::spawn(move || {
                        shell_execute(HWND::default(), "open", &dir.to_string_lossy(), None);
                    });
                }
                MENU_STARTUP => {
                    let current = is_startup_enabled();
                    let _ = set_startup_enabled(!current);
                }
                MENU_SETTINGS => {
                    hide_panel_unlocked();
                    let exe_path = std::env::current_exe()
                        .ok()
                        .and_then(|p| p.parent().map(|d| d.join("win-lite-settings.exe")));
                    if let Some(path) = exe_path {
                        if path.exists() {
                            std::thread::spawn(move || {
                                shell_execute(
                                    HWND::default(),
                                    "open",
                                    &path.to_string_lossy(),
                                    Some("--tab quicksearch"),
                                );
                            });
                        }
                    }
                }
                MENU_QUIT => {
                    let _ = DestroyWindow(hwnd);
                }
                PWR_LOCK => {
                    hide_panel_unlocked();
                    run_power_action(hwnd, "lock");
                }
                PWR_SLEEP => {
                    hide_panel_unlocked();
                    run_power_action(hwnd, "sleep");
                }
                PWR_RESTART => {
                    hide_panel_unlocked();
                    run_power_action(hwnd, "restart");
                }
                PWR_SHUTDOWN => {
                    hide_panel_unlocked();
                    run_power_action(hwnd, "shutdown");
                }
                CTX_OPEN => {
                    let entry = {
                        let mut guard = APP_STATE.lock();
                        guard.as_mut().and_then(|s| s.context_target.take())
                    };
                    if let Some(e) = entry {
                        launch_and_hide_unlocked(&e, false);
                    }
                }
                CTX_RUN_AS_ADMIN => {
                    let entry = {
                        let mut guard = APP_STATE.lock();
                        guard.as_mut().and_then(|s| s.context_target.take())
                    };
                    if let Some(e) = entry {
                        launch_entry_elevated_and_hide_unlocked(&e);
                    }
                }
                CTX_CLIP_PASTE => {
                    let entry = {
                        let mut guard = APP_STATE.lock();
                        guard.as_mut().and_then(|s| s.context_target.take())
                    };
                    if let Some(e) = entry {
                        launch_and_hide_unlocked(&e, false);
                    }
                }
                CTX_CLIP_COPY => {
                    let text = {
                        let mut guard = APP_STATE.lock();
                        guard
                            .as_mut()
                            .and_then(|s| s.context_target.take())
                            .map(|e| e.launch_target)
                    };
                    if let Some(t) = text {
                        copy_to_clipboard(hwnd, &t);
                        hide_panel_unlocked();
                    }
                }
                CTX_CLIP_PIN_TOGGLE => {
                    let pins_to_save = {
                        let mut guard = APP_STATE.lock();
                        guard.as_mut().and_then(|state| {
                            let entry = state.context_target.take()?;
                            if state.clipboard.toggle_pin(&entry.launch_target).is_some() {
                                refresh_search_results(state);
                                Some(state.clipboard.pinned_texts())
                            } else {
                                None
                            }
                        })
                    };
                    if let Some(pins) = pins_to_save {
                        std::thread::spawn(move || save_clipboard_pins(&pins));
                        let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, false);
                    }
                }
                CTX_CLIP_DELETE => {
                    let (pins_to_save, sync_spot) = {
                        let mut guard = APP_STATE.lock();
                        if let Some(state) = guard.as_mut() {
                            if let Some(entry) = state.context_target.take() {
                                if state.clipboard.remove(&entry.launch_target) {
                                    refresh_search_results(state);
                                    (
                                        Some(state.clipboard.pinned_texts()),
                                        state.mode == PanelMode::Spotlight,
                                    )
                                } else {
                                    (None, false)
                                }
                            } else {
                                (None, false)
                            }
                        } else {
                            (None, false)
                        }
                    };
                    if let Some(pins) = pins_to_save {
                        std::thread::spawn(move || save_clipboard_pins(&pins));
                        if sync_spot {
                            sync_spotlight_height_unlocked(hwnd);
                        }
                        let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, false);
                    }
                }
                CTX_OPEN_FOLDER => {
                    let entry = {
                        let mut guard = APP_STATE.lock();
                        guard.as_mut().and_then(|s| s.context_target.take())
                    };
                    if let Some(e) = entry {
                        launch_and_hide_unlocked(&e, true);
                    }
                }
                CTX_PIN_TOGGLE => {
                    let changed = {
                        let mut guard = APP_STATE.lock();
                        if let Some(state) = guard.as_mut() {
                            if let Some(entry) = state.context_target.take() {
                                toggle_pin(state, &entry.name);
                                true
                            } else {
                                false
                            }
                        } else {
                            false
                        }
                    };
                    if changed {
                        let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, false);
                    }
                }
                CTX_MOVE_FRONT => {
                    let changed = {
                        let mut guard = APP_STATE.lock();
                        if let Some(state) = guard.as_mut() {
                            if let Some(entry) = state.context_target.take() {
                                sync_resolved_pin_names(state);
                                if move_pin_to_front(&mut state.pinned_names, &entry.name) {
                                    save_pins_async(state);
                                    true
                                } else {
                                    false
                                }
                            } else {
                                false
                            }
                        } else {
                            false
                        }
                    };
                    if changed {
                        let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, false);
                    }
                }
                CTX_CLEAR_RECENTLY_INSTALLED => {
                    let store_to_save = {
                        let mut guard = APP_STATE.lock();
                        guard.as_mut().and_then(|state| {
                            if state.recently_installed.clear_items() {
                                Some(state.recently_installed.clone())
                            } else {
                                None
                            }
                        })
                    };
                    if let Some(store) = store_to_save {
                        std::thread::spawn(move || store.save());
                        let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, false);
                    }
                }
                CTX_COPY_PATH => {
                    let path = {
                        let mut guard = APP_STATE.lock();
                        guard
                            .as_mut()
                            .and_then(|s| s.context_target.take())
                            .map(|e| e.launch_target)
                    };
                    if let Some(p) = path {
                        copy_to_clipboard(hwnd, &p);
                    }
                }
                CTX_FOLDER_NEW => {
                    let changed = {
                        let mut guard = APP_STATE.lock();
                        if let Some(state) = guard.as_mut() {
                            if let Some(entry) = state.context_target.take() {
                                let fid = create_app_folder(
                                    &mut state.app_folders,
                                    "",
                                    &[&entry.name],
                                );
                                let init_name = state
                                    .app_folders
                                    .iter()
                                    .find(|f| f.id == fid)
                                    .map(|f| f.name.clone())
                                    .unwrap_or_else(|| "New folder".to_string());
                                state.expanded_folders.insert(fid.clone());
                                state.renaming_folder = Some((fid, init_name));
                                save_app_folders_async(state);
                                true
                            } else {
                                false
                            }
                        } else {
                            false
                        }
                    };
                    if changed {
                        let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, false);
                    }
                }
                CTX_FOLDER_REMOVE_APP => {
                    let changed = {
                        let mut guard = APP_STATE.lock();
                        if let Some(state) = guard.as_mut() {
                            if let Some(entry) = state.context_target.take() {
                                if remove_app_from_folder(&mut state.app_folders, &entry.name) {
                                    save_app_folders_async(state);
                                    true
                                } else {
                                    false
                                }
                            } else {
                                false
                            }
                        } else {
                            false
                        }
                    };
                    if changed {
                        let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, false);
                    }
                }
                CTX_FOLDER_RENAME => {
                    let changed = {
                        let mut guard = APP_STATE.lock();
                        if let Some(state) = guard.as_mut() {
                            if let Some(fid) = state.context_folder_id.take() {
                                if let Some(name) = state
                                    .app_folders
                                    .iter()
                                    .find(|f| f.id == fid)
                                    .map(|f| f.name.clone())
                                {
                                    state.renaming_folder = Some((fid, name));
                                    true
                                } else {
                                    false
                                }
                            } else {
                                false
                            }
                        } else {
                            false
                        }
                    };
                    if changed {
                        let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, false);
                    }
                }
                CTX_FOLDER_DELETE => {
                    let changed = {
                        let mut guard = APP_STATE.lock();
                        if let Some(state) = guard.as_mut() {
                            if let Some(fid) = state.context_folder_id.take() {
                                if delete_app_folder(&mut state.app_folders, &fid) {
                                    state.expanded_folders.remove(&fid);
                                    if matches!(&state.renaming_folder, Some((rid, _)) if rid == &fid)
                                    {
                                        state.renaming_folder = None;
                                    }
                                    save_app_folders_async(state);
                                    true
                                } else {
                                    false
                                }
                            } else {
                                false
                            }
                        } else {
                            false
                        }
                    };
                    if changed {
                        let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, false);
                    }
                }
                cmd if (CTX_FOLDER_MOVE_BASE..CTX_FOLDER_MOVE_BASE + 100).contains(&cmd) => {
                    let folder_idx = cmd - CTX_FOLDER_MOVE_BASE;
                    let changed = {
                        let mut guard = APP_STATE.lock();
                        if let Some(state) = guard.as_mut() {
                            if let Some(entry) = state.context_target.take() {
                                if let Some(fid) =
                                    state.app_folders.get(folder_idx).map(|f| f.id.clone())
                                {
                                    if add_app_to_folder(&mut state.app_folders, &fid, &entry.name)
                                    {
                                        save_app_folders_async(state);
                                    }
                                    state.expanded_folders.insert(fid);
                                    true
                                } else {
                                    false
                                }
                            } else {
                                false
                            }
                        } else {
                            false
                        }
                    };
                    if changed {
                        let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, false);
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let _ = BeginPaint(hwnd, &mut ps);
            paint_panel_d2d(hwnd);
            let _ = ValidateRect(hwnd, None);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_DESTROY => {
            STOP_BG_WORKERS.store(true, Ordering::SeqCst);
            let _ = KillTimer(hwnd, TIMER_INIT_GUARD);
            let _ = KillTimer(hwnd, TIMER_GUARDIAN);
            let _ = KillTimer(hwnd, TIMER_SEARCH);
            let _ = UnregisterHotKey(hwnd, HOTKEY_ID);
            clip_win::unregister_clipboard_listener(hwnd);
            guardian::resume_all();
            let (hook_raw, mouse_hook_raw, tray_raw, tray_added, icons, watchers) = {
                let mut guard = APP_STATE.lock();
                guard
                    .as_mut()
                    .map(|s| {
                        let h = s.hook_raw;
                        let mh = s.mouse_hook_raw;
                        let t = s.tray_icon_raw;
                        let ta = s.tray_added;
                        s.hook_raw = 0;
                        s.mouse_hook_raw = 0;
                        s.tray_icon_raw = 0;
                        s.tray_added = false;
                        (h, mh, t, ta, Some(Arc::clone(&s.icons)), s.watchers.take())
                    })
                    .unwrap_or((0, 0, 0, false, None, None))
            };
            if let Some(mut w) = watchers {
                w.stop();
            }
            if let Some(ic) = icons {
                ic.clear();
            }
            if hook_raw != 0 {
                let _ = UnhookWindowsHookEx(HHOOK(hook_raw as *mut _));
            }
            if mouse_hook_raw != 0 {
                let _ = UnhookWindowsHookEx(HHOOK(mouse_hook_raw as *mut _));
            }
            if tray_added {
                remove_tray_icon(hwnd);
            }
            if tray_raw != 0 {
                let _ = DestroyIcon(HICON(tray_raw as *mut _));
            }
            D2D.with(|cell| {
                *cell.borrow_mut() = None;
            });
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => {
            let tm = WINLITE_THEME_MSG.load(Ordering::Relaxed);
            if tm != 0 && msg == tm {
                sync_live_theme(hwnd, None);
                return LRESULT(0);
            }
            let lm = WINLITE_LANG_MSG.load(Ordering::Relaxed);
            if lm != 0 && msg == lm {
                win_lite_core::i18n::reload_language();
                let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, false);
                return LRESULT(0);
            }
            let cm = WINLITE_CONFIG_MSG.load(Ordering::Relaxed);
            if cm != 0 && msg == cm {
                let new_cfg = Config::load_or_create();
                let (resume_guardian, hotkey_changed, tray_info) = {
                    let mut guard = APP_STATE.lock();
                    if let Some(state) = guard.as_mut() {
                        let was_frozen = state.config.freeze_windows_search;
                        let hk_changed = state.config.hotkey != new_cfg.hotkey;
                        state.config = new_cfg.clone();
                        (
                            was_frozen && !new_cfg.freeze_windows_search,
                            hk_changed,
                            (state.tray_added, state.indexed_count),
                        )
                    } else {
                        (false, false, (false, 0))
                    }
                };
                if hotkey_changed {
                    let _ = UnregisterHotKey(hwnd, HOTKEY_ID);
                    let (mods, vk) = parse_hotkey(&new_cfg.hotkey);
                    if RegisterHotKey(hwnd, HOTKEY_ID, mods, vk).is_err() {
                        let (fb_mods, fb_vk) = parse_hotkey("Alt+Space");
                        if RegisterHotKey(hwnd, HOTKEY_ID, fb_mods, fb_vk).is_err() {
                            let (fb2_mods, fb2_vk) = parse_hotkey("Ctrl+Space");
                            let _ = RegisterHotKey(hwnd, HOTKEY_ID, fb2_mods, fb2_vk);
                        }
                    }
                    if tray_info.0 {
                        let tip = if tray_info.1 > 0 {
                            format!("QuickSearch ({}) - {} items", new_cfg.hotkey, tray_info.1)
                        } else {
                            format!("QuickSearch ({})", new_cfg.hotkey)
                        };
                        update_tray_tooltip(hwnd, &tip);
                    }
                }
                sync_hook_flags(&new_cfg);
                if resume_guardian {
                    guardian::resume_all();
                }
                return LRESULT(0);
            }
            let tc = TASKBAR_CREATED_MSG.load(Ordering::Relaxed);
            if tc != 0 && msg == tc {
                let info = {
                    let guard = APP_STATE.lock();
                    guard.as_ref().map(|s| {
                        (
                            s.config.hotkey.clone(),
                            s.tray_icon_raw,
                            s.tray_added,
                            s.indexed_count,
                            s.config.freeze_windows_search,
                            s.config.persist_settings,
                            s.config.resolved_file_explorer(),
                        )
                    })
                };
                if let Some((hotkey, tray_raw, tray_added, count, should_freeze, persist, custom_exp)) = info {
                    if tray_added && tray_raw != 0 {
                        add_tray_icon(hwnd, &hotkey, HICON(tray_raw as *mut _));
                        if count > 0 {
                            update_tray_tooltip(
                                hwnd,
                                &format!("QuickSearch ({hotkey}) - {count} items"),
                            );
                        }
                    }
                    std::thread::spawn(move || {
                        refresh_start_rect_cache();
                        if persist {
                            ensure_persistent_settings(true, custom_exp.as_deref());
                        }
                    });
                    if should_freeze {
                        let _ = SetTimer(hwnd, TIMER_INIT_GUARD, 2_000, None);
                    }
                }
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }
}

unsafe fn show_qs_menu(hwnd: HWND, pt: POINT, align: MenuAlign, items: &[MenuItem], from_tray: bool) {
    let preset = {
        let guard = APP_STATE.lock();
        guard.as_ref().map(|s| s.theme_preset).unwrap_or_default()
    };
    let sys_mode = theme::win::read_system_theme_mode();
    let accent = theme::win::read_dwm_accent_color();
    PANEL_MENU_OPEN.store(true, Ordering::SeqCst);
    if from_tray {
        force_foreground(hwnd);
    } else {
        let _ = SetForegroundWindow(hwnd);
    }
    let chosen = show_popup_menu(hwnd, pt, align, preset, sys_mode, accent, items);
    PANEL_MENU_OPEN.store(false, Ordering::SeqCst);
    if let Some(id) = chosen {
        let _ = PostMessageW(hwnd, WM_COMMAND, WPARAM(id), LPARAM(0));
    }
}

unsafe fn show_options_menu(hwnd: HWND, from_tray: bool) {
    let mut pt = POINT { x: 0, y: 0 };
    let _ = GetCursorPos(&mut pt);
    if !from_tray {
        let items = [
            MenuItem::action(MENU_EXPLORER, "File Explorer").with_glyph("\u{E8B7}"),
            MenuItem::action(MENU_DOWNLOADS, "Downloads").with_glyph("\u{E896}"),
            MenuItem::action(MENU_DOCUMENTS, "Documents").with_glyph("\u{E8A5}"),
            MenuItem::separator(),
            MenuItem::action(MENU_SETTINGS, &win_lite_core::i18n::tr("tb.settings", "Win-Lite Settings")).with_glyph("\u{E713}"),
        ];
        show_qs_menu(hwnd, pt, MenuAlign::BottomRight, &items, false);
        return;
    }

    let hotkey = {
        let guard = APP_STATE.lock();
        guard
            .as_ref()
            .map(|s| s.config.hotkey.clone())
            .unwrap_or_else(|| "Alt+Space".to_string())
    };
    let items = [
        MenuItem::action(MENU_OPEN, "Open Search")
            .with_glyph("\u{E721}")
            .with_shortcut(hotkey),
        MenuItem::separator(),
        MenuItem::action(MENU_SETTINGS, &win_lite_core::i18n::tr("tb.settings", "Win-Lite Settings")).with_glyph("\u{E713}"),
    ];

    show_qs_menu(hwnd, pt, MenuAlign::BottomRight, &items, from_tray);
}

unsafe fn show_power_menu(hwnd: HWND) {
    let items = [
        MenuItem::action(PWR_LOCK, "Lock").with_glyph("\u{E72E}"),
        MenuItem::action(PWR_SLEEP, "Sleep").with_glyph("\u{E708}"),
        MenuItem::separator(),
        MenuItem::action(PWR_RESTART, "Restart").with_glyph("\u{E777}"),
        MenuItem::action(PWR_SHUTDOWN, "Shut down")
            .with_glyph("\u{E7E8}")
            .with_danger(true),
    ];
    let mut pt = POINT { x: 0, y: 0 };
    let _ = GetCursorPos(&mut pt);
    show_qs_menu(hwnd, pt, MenuAlign::BottomRight, &items, false);
}

unsafe fn show_recently_installed_menu(hwnd: HWND) {
    let items = [MenuItem::action(CTX_CLEAR_RECENTLY_INSTALLED, "Clear list").with_glyph("\u{E74D}")];
    let mut pt = POINT { x: 0, y: 0 };
    let _ = GetCursorPos(&mut pt);
    show_qs_menu(hwnd, pt, MenuAlign::TopLeft, &items, false);
}

unsafe fn show_folder_context_menu(hwnd: HWND) {
    let items = [
        MenuItem::action(CTX_FOLDER_RENAME, "Rename folder").with_glyph("\u{E8AC}"),
        MenuItem::separator(),
        MenuItem::action(CTX_FOLDER_DELETE, "Delete folder (ungroup apps)").with_glyph("\u{E74D}"),
    ];
    let mut pt = POINT { x: 0, y: 0 };
    let _ = GetCursorPos(&mut pt);
    show_qs_menu(hwnd, pt, MenuAlign::TopLeft, &items, false);
}

unsafe fn show_item_context_menu(
    hwnd: HWND,
    currently_pinned: bool,
    in_recently_installed: bool,
    folder_opts: Option<(Vec<(usize, String)>, Option<String>)>,
    is_clipboard: bool,
    clip_pinned: bool,
    can_run_admin: bool,
) {
    let items = if is_clipboard {
        vec![
            MenuItem::action(CTX_CLIP_PASTE, "Paste").with_glyph("\u{E77F}"),
            MenuItem::action(CTX_CLIP_COPY, "Copy").with_glyph("\u{E8C8}"),
            MenuItem::separator(),
            if clip_pinned {
                MenuItem::action(CTX_CLIP_PIN_TOGGLE, "Unpin").with_glyph("\u{E77A}")
            } else {
                MenuItem::action(CTX_CLIP_PIN_TOGGLE, "Pin").with_glyph("\u{E718}")
            },
            MenuItem::action(CTX_CLIP_DELETE, "Delete")
                .with_glyph("\u{E74D}")
                .with_danger(true),
        ]
    } else {
        let mut v = vec![MenuItem::action(CTX_OPEN, "Open").with_glyph("\u{E8E5}")];
        if can_run_admin {
            v.push(MenuItem::action(CTX_RUN_AS_ADMIN, "Run as administrator").with_glyph("\u{E7EF}"));
        }
        v.push(MenuItem::action(CTX_OPEN_FOLDER, "Open location").with_glyph("\u{E8B7}"));
        v.push(MenuItem::separator());
        if currently_pinned {
            v.push(MenuItem::action(CTX_MOVE_FRONT, "Move to front").with_glyph("\u{E74A}"));
            v.push(MenuItem::action(CTX_PIN_TOGGLE, "Unpin").with_glyph("\u{E77A}"));
        } else {
            v.push(MenuItem::action(CTX_PIN_TOGGLE, "Pin to Start").with_glyph("\u{E718}"));
        }
        v.push(MenuItem::action(CTX_COPY_PATH, "Copy path").with_glyph("\u{E8C8}"));
        if let Some((other_folders, cur_folder_name)) = folder_opts {
            v.push(MenuItem::separator());
            v.push(MenuItem::action(CTX_FOLDER_NEW, "Move to new folder...").with_glyph("\u{E8F4}"));
            for (idx, fname) in other_folders {
                let label = format!("Move to '{fname}'");
                v.push(MenuItem::action(CTX_FOLDER_MOVE_BASE + idx, &label).with_glyph("\u{E8B7}"));
            }
            if let Some(cur_name) = cur_folder_name {
                let label = format!("Remove from '{cur_name}'");
                v.push(MenuItem::action(CTX_FOLDER_REMOVE_APP, &label).with_glyph("\u{E711}"));
            }
        }
        if in_recently_installed {
            v.push(MenuItem::separator());
            v.push(MenuItem::action(CTX_CLEAR_RECENTLY_INSTALLED, "Clear list").with_glyph("\u{E74D}"));
        }
        v
    };

    let mut pt = POINT { x: 0, y: 0 };
    let _ = GetCursorPos(&mut pt);
    show_qs_menu(hwnd, pt, MenuAlign::TopLeft, &items, false);
}

fn hit_test(hitboxes: &[HitRect], x: i32, y: i32) -> Option<usize> {
    for (i, h) in hitboxes.iter().enumerate().rev() {
        if x >= h.rect.left && x < h.rect.right && y >= h.rect.top && y < h.rect.bottom {
            return Some(i);
        }
    }
    None
}

fn push_clipped_hitbox(
    hitboxes: &mut Vec<HitRect>,
    rc: RectF,
    clip_top: f32,
    clip_bot: f32,
    action: HitAction,
    context_entry: Option<IndexEntry>,
) -> usize {
    let mut r = rc.to_rect();
    r.top = r.top.max(clip_top.round() as i32);
    r.bottom = r.bottom.min(clip_bot.round() as i32);
    let idx = hitboxes.len();
    if r.bottom > r.top && r.right > r.left {
        hitboxes.push(HitRect {
            rect: r,
            action,
            context_entry,
            in_recently_installed: false,
    context_folder_id: None,
        });
    } else {
        hitboxes.push(HitRect {
            rect: RECT::default(),
            action,
            context_entry,
            in_recently_installed: false,
    context_folder_id: None,
        });
    }
    idx
}

struct PaintSnapshot {
    icons: Arc<AsyncIconStore>,
    mode: PanelMode,
    edit_pins: bool,
    search_filter: SearchFilter,
    query: String,
    scope_dir: Option<String>,
    cursor_chars: usize,
    results: Vec<SearchResult>,
    search_pending: bool,
    selected_idx: usize,
    pinned_apps: Vec<IndexEntry>,
    recently_installed: Vec<IndexEntry>,
    all_apps_rows: Vec<AllAppsRow>,
    renaming_folder: Option<(String, String)>,
    all_apps_dragging: Option<(IndexEntry, i32, i32)>,
    show_hidden_apps: bool,
    hidden_apps_count: usize,
    start_scroll: i32,
    dragging_scrollbar: bool,
    pin_dragging: Option<(usize, i32, i32, String)>,
    pinned_names: Vec<String>,
    prev_hover: Option<usize>,
    theme_preset: ThemePreset,
    theme_mode: ThemeMode,
    palette: QuickSearchPalette,
}

fn draw_icon_d2d(
    r: &mut D2dRenderer,
    icon_data: Option<(String, Arc<IconPixels>)>,
    dest: RectF,
    opacity: f32,
) {
    if let Some((key, pixels)) = icon_data {
        if let Some(bmp) = r.get_or_upload_icon(&key, &pixels) {
            r.draw_bitmap(&bmp, dest, opacity);
        }
    }
}

unsafe fn paint_panel_d2d(hwnd: HWND) {
    let snap = {
        let guard = APP_STATE.lock();
        let Some(state) = guard.as_ref() else {
            return;
        };
        let pinned_apps = if state.mode == PanelMode::Start {
            resolve_pinned_apps(state)
        } else {
            Vec::new()
        };
        let recently_installed = if state.mode == PanelMode::Start {
            state.recently_installed.to_index_entries()
        } else {
            Vec::new()
        };
        let (all_apps_rows, hidden_apps_count) = if state.mode == PanelMode::Start {
            resolve_all_apps_rows(state)
        } else {
            (Vec::new(), 0)
        };
        PaintSnapshot {
            icons: Arc::clone(&state.icons),
            mode: state.mode,
            edit_pins: state.edit_pins,
            search_filter: state.search_filter,
            query: state.query.clone(),
            scope_dir: state.scope_dir.clone(),
            cursor_chars: state.cursor_chars,
            results: state.results.clone(),
            search_pending: state.search_debounce.is_pending(),
            selected_idx: state.selected_idx,
            pinned_apps,
            recently_installed,
            all_apps_rows,
            renaming_folder: state.renaming_folder.clone(),
            all_apps_dragging: state.all_apps_dragging.clone(),
            show_hidden_apps: state.show_hidden_apps,
            hidden_apps_count,
            start_scroll: state.start_scroll,
            dragging_scrollbar: state.dragging_scrollbar,
            pin_dragging: state.pin_dragging.clone(),
            pinned_names: state.pinned_names.clone(),
            prev_hover: state.hover_idx,
            theme_preset: state.theme_preset,
            theme_mode: state.theme_mode,
            palette: state.palette,
        }
    };

    let mut client = RECT::default();
    let _ = GetClientRect(hwnd, &mut client);
    let width = (client.right - client.left).max(1) as f32;
    let height = (client.bottom - client.top).max(1) as f32;
    let scale = dpi_scale(hwnd);

    let mut new_hitboxes: Vec<HitRect> = Vec::with_capacity(192);
    let mut new_pin_slots: Vec<(usize, RECT)> = Vec::with_capacity(32);
    let mut new_folder_drops: Vec<(String, RECT)> = Vec::with_capacity(16);
    let mut new_all_apps_drops: Vec<(IndexEntry, RECT)> = Vec::with_capacity(64);
    let mut new_start_total_h = 0i32;
    let mut new_start_view_h = 500i32;
    let mut new_start_all_apps_y = 0i32;
    let mut new_scroll_track = RECT::default();
    let mut clamped_scroll = snap.start_scroll;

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
        r.set_use_squircles(snap.theme_preset.use_squircles());

        let pal = snap.palette;
        let col_glass_top = to_color_f(pal.glass_top);
        let col_glass_bot = to_color_f(pal.glass_bot);
        let col_spotlight_top = to_color_f(pal.spotlight_top);
        let col_spotlight_bot = to_color_f(pal.spotlight_bot);
        let col_sheen_top = to_color_f(pal.sheen_top);
        let col_rim_top = to_color_f(pal.rim_top);
        let col_rim_mid = to_color_f(pal.rim_mid);
        let col_rim_bot = to_color_f(pal.rim_bot);
        let col_card_top = to_color_f(pal.card_top);
        let col_card_bot = to_color_f(pal.card_bot);
        let col_pill_top = to_color_f(pal.pill_top);
        let col_pill_bot = to_color_f(pal.pill_bot);
        let col_selected_top = to_color_f(pal.selected_top);
        let col_selected_bot = to_color_f(pal.selected_bot);
        let col_input_bg = to_color_f(pal.input_bg);
        let col_pill_hover = to_color_f(pal.pill_hover);
        let col_card = to_color_f(pal.card);
        let col_hover = to_color_f(pal.hover);
        let col_hairline = to_color_f(pal.hairline);
        let col_text = to_color_f(pal.text);
        let col_muted = to_color_f(pal.muted);
        let col_accent = to_color_f(pal.accent);
        let col_accent_deep = to_color_f(pal.accent_deep);
        let col_accent_border = to_color_f(pal.accent_border);
        let col_accent_soft_border = to_color_f(pal.accent_soft_border);
        let col_scope_bg = to_color_f(pal.scope_bg);
        let col_footer = to_color_f(pal.footer);
        let col_danger = to_color_f(pal.danger);
        let col_badge_bg = to_color_f(pal.badge_bg);
        let col_scrollbar = to_color_f(pal.scrollbar);
        let col_scrollbar_hover = to_color_f(pal.scrollbar_hover);
        let col_drag_ghost_bg = to_color_f(pal.drag_ghost_bg);
        let col_avatar_text = to_color_f(pal.avatar_text);

        r.clear(ColorF::rgba(0.0, 0.0, 0.0, 0.0));
        let (bg_top, bg_bot) = if snap.mode == PanelMode::Spotlight {
            (col_spotlight_top, col_spotlight_bot)
        } else {
            (col_glass_top, col_glass_bot)
        };
        r.fill_rounded_gradient_v(RectF::new(0.0, 0.0, width, height), 0.0, bg_top, bg_bot);
        if col_sheen_top.a > 0.001 {
            let sheen_h = pxf(22.0, scale).min(height * 0.45);
            let sheen_zero = ColorF::rgba(col_sheen_top.r, col_sheen_top.g, col_sheen_top.b, 0.0);
            r.fill_rounded_gradient_v(
                RectF::new(0.0, 0.0, width, sheen_h),
                0.0,
                col_sheen_top,
                sheen_zero,
            );
        }
        if snap.mode == PanelMode::Spotlight && snap.query.trim().is_empty() {
            r.stroke_rounded_gradient_v(
                RectF::new(1.0, 1.0, width - 2.0, height - 2.0),
                (height - 2.0) * 0.5,
                1.25,
                &[(0.0, col_rim_top), (0.42, col_rim_mid), (1.0, col_rim_bot)],
            );
        } else if snap.mode == PanelMode::Spotlight {
            // Use circular arc matching CreateRoundRectRgn for the outer window rim.
            r.set_use_squircles(false);
            r.stroke_rounded_gradient_v(
                RectF::new(1.0, 1.0, width - 2.0, height - 2.0),
                (pxf(SPOTLIGHT_EXPANDED_RADIUS as f32, scale) - 1.0).max(4.0),
                1.25,
                &[(0.0, col_rim_top), (0.42, col_rim_mid), (1.0, col_rim_bot)],
            );
            r.set_use_squircles(snap.theme_preset.use_squircles());
        } else {
            r.stroke_rounded_gradient_v(
                RectF::new(0.5, 0.5, width - 1.0, height - 1.0),
                pxf(8.0, scale),
                1.0,
                &[(0.0, col_rim_top), (0.42, col_rim_mid), (1.0, col_rim_bot)],
            );
        }

        if snap.mode == PanelMode::Spotlight {
            let bar_h = pxf(SPOTLIGHT_BAR_H as f32, scale);
            let expanded = !snap.query.trim().is_empty();
            let bar_rc = RectF::new(0.0, 0.0, width, bar_h);
            if expanded {
                r.draw_line(
                    pxf(14.0, scale),
                    bar_h,
                    width - pxf(14.0, scale),
                    bar_h,
                    col_hairline,
                    1.0,
                );
            }

            let pad_x = pxf(22.0, scale);
            r.draw_text(
                "\u{E721}",
                RectF::new(pad_x, bar_rc.y, pxf(28.0, scale), bar_rc.h),
                pxf(18.5, scale),
                FontKind::Glyph,
                Align::Center,
                col_accent,
                false,
            );

            let mut input_left = pad_x + pxf(36.0, scale);
            if let Some(scope) = snap.scope_dir.as_deref() {
                let fname = Path::new(scope)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(scope);
                let ptxt = format!("in {fname}  ×");
                let tw = r.measure_text_width(&ptxt, pxf(12.0, scale), FontKind::Medium);
                let pw = (tw + pxf(20.0, scale)).min(pxf(180.0, scale));
                let chip_h = pxf(28.0, scale);
                let prc = RectF::new(
                    input_left,
                    bar_rc.y + (bar_rc.h - chip_h) * 0.5,
                    pw,
                    chip_h,
                );
                let chip_idx = new_hitboxes.len();
                r.fill_rounded_rect(
                    prc,
                    chip_h * 0.5,
                    if snap.prev_hover == Some(chip_idx) { col_hover } else { col_scope_bg },
                );
                r.stroke_rounded_rect(prc, chip_h * 0.5, col_accent_border, 1.0);
                r.draw_text(
                    &ptxt,
                    prc,
                    pxf(12.0, scale),
                    FontKind::Medium,
                    Align::Center,
                    col_text,
                    true,
                );
                new_hitboxes.push(HitRect {
                    rect: prc.to_rect(),
                    action: HitAction::ClearScope,
                    context_entry: None,
                    in_recently_installed: false,
    context_folder_id: None,
                });
                input_left += pw + pxf(10.0, scale);
            }

            let mut input_right = width - pad_x;
            if snap.query.trim().is_empty() {
                let badge = "Alt+Space";
                let bw = r.measure_text_width(badge, pxf(11.0, scale), FontKind::Medium) + pxf(18.0, scale);
                let badge_h = pxf(26.0, scale);
                let brc = RectF::new(
                    width - pad_x - bw,
                    bar_rc.y + (bar_rc.h - badge_h) * 0.5,
                    bw,
                    badge_h,
                );
                r.draw_liquid_glass_panel(
                    brc,
                    badge_h * 0.5,
                    col_pill_top,
                    col_pill_bot,
                    col_sheen_top,
                    col_rim_top,
                    col_rim_mid,
                    col_rim_bot,
                );
                r.draw_text(
                    badge,
                    brc,
                    pxf(11.0, scale),
                    FontKind::Medium,
                    Align::Center,
                    col_muted,
                    false,
                );
                input_right = brc.x - pxf(10.0, scale);
            } else if let Some(top) = snap.results.first() {
                if top.entry.kind == EntryKind::Calc {
                    let ans = format!("= {}", top.entry.launch_target);
                    let aw = (r.measure_text_width(&ans, pxf(13.5, scale), FontKind::SemiBold)
                        + pxf(22.0, scale))
                        .min(pxf(190.0, scale));
                    let ans_h = pxf(28.0, scale);
                    let arc = RectF::new(
                        width - pad_x - aw,
                        bar_rc.y + (bar_rc.h - ans_h) * 0.5,
                        aw,
                        ans_h,
                    );
                    r.draw_liquid_glass_panel(
                        arc,
                        ans_h * 0.5,
                        col_selected_top,
                        col_selected_bot,
                        col_sheen_top,
                        col_accent_border,
                        col_rim_mid,
                        col_rim_bot,
                    );
                    r.draw_text(
                        &ans,
                        arc,
                        pxf(13.5, scale),
                        FontKind::SemiBold,
                        Align::Center,
                        col_accent,
                        true,
                    );
                    input_right = arc.x - pxf(10.0, scale);
                }
            }

            let txt_rc = RectF::new(
                input_left,
                bar_rc.y,
                (input_right - input_left).max(60.0),
                bar_rc.h,
            );
            let qfont_sz = pxf(17.5, scale);
            let caret_h = pxf(24.0, scale).min(bar_rc.h - pxf(12.0, scale));
            let caret_y = bar_rc.y + (bar_rc.h - caret_h) * 0.5;
            if snap.query.is_empty() {
                let ph = if let Some(scope) = snap.scope_dir.as_deref() {
                    let fname = Path::new(scope)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .filter(|s| !s.is_empty())
                        .unwrap_or(scope);
                    format!("Search in {fname}...")
                } else {
                    "Spotlight Search — >cmd  @win  $settings  =calc  cb".to_string()
                };
                r.draw_text(&ph, txt_rc, qfont_sz, FontKind::Regular, Align::Left, col_muted, true);
                r.fill_rect(
                    RectF::new(
                        input_left,
                        caret_y,
                        pxf(2.0, scale),
                        caret_h,
                    ),
                    col_accent,
                );
            } else {
                r.draw_text(&snap.query, txt_rc, qfont_sz, FontKind::Regular, Align::Left, col_text, true);
                let pbyte = char_to_byte_idx(&snap.query, snap.cursor_chars);
                let prefix_w = if pbyte > 0 {
                    r.measure_text_width(&snap.query[..pbyte], qfont_sz, FontKind::Regular)
                } else {
                    0.0
                };
                let cx = (input_left + prefix_w).min(input_right - pxf(2.0, scale));
                r.fill_rect(
                    RectF::new(
                        cx,
                        caret_y,
                        pxf(2.0, scale),
                        caret_h,
                    ),
                    col_accent,
                );
            }

            if expanded {
                if snap.results.is_empty() {
                    r.draw_text(
                        if snap.search_pending { "Searching…" } else { "No matches found" },
                        RectF::new(pad_x + pxf(4.0, scale), bar_h + pxf(10.0, scale), width - pad_x * 2.0, pxf(32.0, scale)),
                        pxf(13.5, scale),
                        FontKind::Regular,
                        Align::Left,
                        col_muted,
                        false,
                    );
                } else {
                    let row_h = pxf(SPOTLIGHT_ROW_H as f32, scale);
                    let list_top = bar_h + pxf(6.0, scale);
                    let foot_h = pxf(SPOTLIGHT_FOOTER_H as f32, scale);
                    let foot_y = height - foot_h;
                    let total_res = snap.results.len();
                    let start_idx = if snap.selected_idx >= SPOTLIGHT_MAX_ROWS {
                        (snap.selected_idx + 1 - SPOTLIGHT_MAX_ROWS).min(total_res.saturating_sub(SPOTLIGHT_MAX_ROWS))
                    } else {
                        0
                    };
                    let end_idx = (start_idx + SPOTLIGHT_MAX_ROWS).min(total_res);
                    let i28 = pxf(28.0, scale);
                    let mut ry = list_top;
                    for idx in start_idx..end_idx {
                        let item = &snap.results[idx];
                        let rrc = RectF::new(
                            pxf(12.0, scale),
                            ry + pxf(1.5, scale),
                            width - pxf(24.0, scale),
                            row_h - pxf(3.0, scale),
                        );
                        let h_idx = new_hitboxes.len();
                        let is_sel = idx == snap.selected_idx;
                        if is_sel {
                            r.draw_liquid_glass_panel(
                                rrc,
                                pxf(10.0, scale),
                                col_selected_top,
                                col_selected_bot,
                                col_sheen_top,
                                col_accent_border,
                                col_rim_mid,
                                col_rim_bot,
                            );
                            r.fill_rounded_rect(
                                RectF::new(
                                    rrc.x + pxf(4.0, scale),
                                    rrc.y + pxf(10.0, scale),
                                    pxf(3.0, scale),
                                    rrc.h - pxf(20.0, scale),
                                ),
                                1.5,
                                col_accent,
                            );
                        } else if snap.prev_hover == Some(h_idx) {
                            r.fill_rounded_rect(rrc, pxf(10.0, scale), col_hover);
                        }
                        draw_icon_d2d(
                            r,
                            snap.icons.get_or_queue(&item.entry, 32),
                            RectF::new(
                                rrc.x + pxf(14.0, scale),
                                rrc.y + (rrc.h - i28) * 0.5,
                                i28,
                                i28,
                            ),
                            1.0,
                        );
                        let kind_txt = if is_sel {
                            format!("{}  ↵", kind_label(item.entry.kind))
                        } else {
                            kind_label(item.entry.kind).to_string()
                        };
                        let kw = r.measure_text_width(&kind_txt, pxf(11.0, scale), FontKind::Medium) + pxf(18.0, scale);
                        let text_left = rrc.x + pxf(52.0, scale);
                        let text_w = (rrc.x + rrc.w - kw - pxf(16.0, scale) - text_left).max(80.0);
                        r.draw_text_highlighted(
                            &item.entry.name,
                            RectF::new(text_left, rrc.y + pxf(5.0, scale), text_w, pxf(20.0, scale)),
                            pxf(14.0, scale),
                            FontKind::Medium,
                            Align::Left,
                            col_text,
                            col_accent,
                            &item.match_indices,
                            true,
                        );
                        r.draw_text(
                            &item.entry.subtitle,
                            RectF::new(text_left, rrc.y + pxf(25.0, scale), text_w, pxf(16.0, scale)),
                            pxf(11.5, scale),
                            FontKind::Regular,
                            Align::Left,
                            col_muted,
                            true,
                        );
                        let badge_h = pxf(22.0, scale);
                        let badge_rc = RectF::new(
                            rrc.x + rrc.w - kw - pxf(10.0, scale),
                            rrc.y + (rrc.h - badge_h) * 0.5,
                            kw,
                            badge_h,
                        );
                        if is_sel {
                            r.fill_rounded_rect(badge_rc, badge_h * 0.5, col_pill_top);
                            r.stroke_rounded_rect(badge_rc.inset(0.5, 0.5), (badge_h * 0.5) - 0.5, col_rim_mid, 1.0);
                        }
                        r.draw_text(
                            &kind_txt,
                            badge_rc,
                            pxf(11.0, scale),
                            FontKind::Medium,
                            Align::Center,
                            if is_sel { col_accent } else { col_muted },
                            false,
                        );
                        new_hitboxes.push(HitRect {
                            rect: rrc.to_rect(),
                            action: HitAction::LaunchEntry(item.entry.clone()),
                            context_entry: Some(item.entry.clone()),
                            in_recently_installed: false,
    context_folder_id: None,
                        });
                        ry += row_h;
                    }

                    r.fill_rounded_gradient_v(
                        RectF::new(pxf(1.0, scale), foot_y, width - pxf(2.0, scale), foot_h - pxf(1.0, scale)),
                        0.0,
                        col_footer.with_alpha(col_footer.a * 0.72),
                        col_footer,
                    );
                    r.draw_line(pxf(14.0, scale), foot_y, width - pxf(14.0, scale), foot_y, col_hairline, 1.0);
                    let left_hint = format!("{total_res} match{}", if total_res == 1 { "" } else { "es" });
                    r.draw_text(
                        &left_hint,
                        RectF::new(pxf(24.0, scale), foot_y, pxf(180.0, scale), foot_h),
                        pxf(11.0, scale),
                        FontKind::Regular,
                        Align::Left,
                        col_muted,
                        false,
                    );
                    r.draw_text(
                        &win_lite_core::i18n::tr("qs.footer_hint", "↵ Open  •  Ctrl+↵ Folder  •  Tab Copy  •  Esc Close"),
                        RectF::new(width - pxf(384.0, scale), foot_y, pxf(360.0, scale), foot_h),
                        pxf(11.0, scale),
                        FontKind::Regular,
                        Align::Right,
                        col_muted,
                        false,
                    );
                }
            }

            let _ = r.end_draw();
            return;
        }

        let pad = pxf(28.0, scale);
        let footer_h = pxf(60.0, scale);
        let body_bottom = height - footer_h;

        // 1. Sticky Top Search Pill (True Liquid Glass Pill)
        let pill_rc = RectF::new(pad, pxf(22.0, scale), width - pad * 2.0, pxf(38.0, scale));
        let pill_idx = new_hitboxes.len();
        let pill_hov = snap.prev_hover == Some(pill_idx) && snap.mode != PanelMode::Search;
        r.draw_liquid_glass_panel(
            pill_rc,
            pill_rc.h * 0.5,
            if snap.mode == PanelMode::Search {
                col_input_bg
            } else if pill_hov {
                col_pill_hover
            } else {
                col_pill_top
            },
            col_pill_bot,
            col_sheen_top,
            if snap.mode == PanelMode::Search { col_accent } else { col_rim_top },
            col_rim_mid,
            col_rim_bot,
        );
        if snap.mode == PanelMode::Search {
            r.stroke_rounded_rect(
                pill_rc.inset(0.5, 0.5),
                (pill_rc.h * 0.5) - 0.5,
                col_accent_border,
                1.2,
            );
        }
        new_hitboxes.push(HitRect {
            rect: pill_rc.to_rect(),
            action: HitAction::SearchPill,
            context_entry: None,
            in_recently_installed: false,
    context_folder_id: None,
        });

        r.draw_text(
            "\u{E721}",
            RectF::new(pill_rc.x + pxf(12.0, scale), pill_rc.y, pxf(26.0, scale), pill_rc.h),
            pxf(15.0, scale),
            FontKind::Glyph,
            Align::Center,
            col_accent,
            false,
        );

        let mut input_left = pill_rc.x + pxf(44.0, scale);
        if let Some(scope) = snap.scope_dir.as_deref() {
            let fname = Path::new(scope)
                .file_name()
                .and_then(|n| n.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(scope);
            let ptxt = format!("in {fname}");
            let text_w = r.measure_text_width(&ptxt, pxf(11.5, scale), FontKind::Medium);
            let pw = (text_w + pxf(18.0, scale)).min(pxf(150.0, scale));
            let prc = RectF::new(
                input_left,
                pill_rc.y + pxf(7.0, scale),
                pw,
                pill_rc.h - pxf(14.0, scale),
            );
            r.fill_rounded_rect(prc, pxf(10.0, scale), col_scope_bg);
            r.stroke_rounded_rect(prc, pxf(10.0, scale), col_accent_border, 1.0);
            r.draw_text(
                &ptxt,
                prc,
                pxf(11.5, scale),
                FontKind::Medium,
                Align::Center,
                col_text,
                true,
            );
            input_left += pw + pxf(8.0, scale);
        }

        let txt_rc = RectF::new(
            input_left,
            pill_rc.y,
            (pill_rc.x + pill_rc.w - pxf(16.0, scale) - input_left).max(40.0),
            pill_rc.h,
        );
        if snap.mode == PanelMode::Search {
            if snap.query.is_empty() {
                let ph = if snap.scope_dir.is_some() {
                    "Filter files in this folder..."
                } else {
                    "Type to search, or >cmd  @win  $settings  =calc  cb"
                };
                r.draw_text(ph, txt_rc, pxf(13.0, scale), FontKind::Regular, Align::Left, col_muted, true);
                r.fill_rect(
                    RectF::new(
                        input_left,
                        pill_rc.y + pxf(10.0, scale),
                        pxf(1.8, scale),
                        pill_rc.h - pxf(20.0, scale),
                    ),
                    col_accent,
                );
            } else {
                r.draw_text(
                    &snap.query,
                    txt_rc,
                    pxf(13.0, scale),
                    FontKind::Regular,
                    Align::Left,
                    col_text,
                    true,
                );
                let pbyte = char_to_byte_idx(&snap.query, snap.cursor_chars);
                let prefix_w = if pbyte > 0 {
                    r.measure_text_width(&snap.query[..pbyte], pxf(13.0, scale), FontKind::Regular)
                } else {
                    0.0
                };
                let cx = (input_left + prefix_w).min(pill_rc.x + pill_rc.w - pxf(16.0, scale));
                r.fill_rect(
                    RectF::new(
                        cx,
                        pill_rc.y + pxf(10.0, scale),
                        pxf(1.8, scale),
                        pill_rc.h - pxf(20.0, scale),
                    ),
                    col_accent,
                );
            }
        } else {
            r.draw_text(
                "Search for apps, settings, and documents",
                txt_rc,
                pxf(13.0, scale),
                FontKind::Regular,
                Align::Left,
                col_muted,
                true,
            );
        }

        // 2. Body
        match snap.mode {
            PanelMode::Start => {
                let scroll_top = pxf(74.0, scale);
                let view_h = (body_bottom - scroll_top).max(1.0);
                new_start_view_h = view_h.round() as i32;

                let content_right = width - pad - pxf(10.0, scale);
                let grid_w = (content_right - pad).max(200.0);
                let cols = 6;
                let tile_w = grid_w / cols as f32;
                let tile_h = pxf(90.0, scale);

                let add_tile_count = if snap.edit_pins || snap.pinned_apps.is_empty() { 1 } else { 0 };
                let pin_slots = snap.pinned_apps.len() + add_tile_count;
                let pin_rows = ((pin_slots + cols - 1) / cols).max(1);
                let pin_hdr_h = pxf(34.0, scale);
                let pin_grid_h = pin_rows as f32 * tile_h;

                let has_recent = !snap.recently_installed.is_empty();
                let rec_hdr_h = pxf(32.0, scale);
                let rec_row_h = pxf(52.0, scale);
                let rec_rows = (snap.recently_installed.len() + 1) / 2;
                let rec_grid_h = if has_recent { rec_rows as f32 * rec_row_h } else { 0.0 };

                let all_hdr_h = pxf(36.0, scale);
                let all_rows_h: f32 = snap
                    .all_apps_rows
                    .iter()
                    .map(|row| all_apps_row_height(row, scale))
                    .sum();

                let gap_sec = pxf(18.0, scale);
                let all_apps_rel_y = if has_recent {
                    pxf(6.0, scale) + pin_hdr_h + pin_grid_h + gap_sec + rec_hdr_h + rec_grid_h + gap_sec
                } else {
                    pxf(6.0, scale) + pin_hdr_h + pin_grid_h + gap_sec
                };
                let total_h = all_apps_rel_y + all_hdr_h + all_rows_h + pxf(16.0, scale);

                new_start_all_apps_y = all_apps_rel_y.round() as i32;
                new_start_total_h = total_h.round() as i32;
                let max_scroll = (new_start_total_h - new_start_view_h).max(0);
                clamped_scroll = clamped_scroll.clamp(0, max_scroll);

                let origin_y = scroll_top - clamped_scroll as f32;
                r.push_clip(RectF::new(0.0, scroll_top, width, view_h));

                // --- Section A: Pinned ---
                let pin_hdr_y = origin_y + pxf(6.0, scale);
                if pin_hdr_y + pin_hdr_h > scroll_top && pin_hdr_y < body_bottom {
                    r.draw_text(
                        &win_lite_core::i18n::tr("qs.pinned", "Pinned"),
                        RectF::new(pad + pxf(4.0, scale), pin_hdr_y, pxf(80.0, scale), pxf(24.0, scale)),
                        pxf(14.5, scale),
                        FontKind::SemiBold,
                        Align::Left,
                        col_text,
                        false,
                    );
                    if snap.edit_pins {
                        r.draw_text(
                            "Drag tiles to reorder  •  Click × to unpin",
                            RectF::new(
                                pad + pxf(72.0, scale),
                                pin_hdr_y + pxf(1.0, scale),
                                content_right - pad - pxf(224.0, scale),
                                pxf(22.0, scale),
                            ),
                            pxf(11.0, scale),
                            FontKind::Regular,
                            Align::Left,
                            col_accent,
                            true,
                        );
                    }

                    let all_btn = RectF::new(
                        content_right - pxf(70.0, scale),
                        pin_hdr_y,
                        pxf(70.0, scale),
                        pxf(24.0, scale),
                    );
                    let ab_idx = new_hitboxes.len();
                    r.draw_liquid_glass_panel(
                        all_btn,
                        pxf(8.0, scale),
                        if snap.prev_hover == Some(ab_idx) { col_hover } else { col_card_top },
                        col_card_bot,
                        col_sheen_top,
                        col_rim_top,
                        col_rim_mid,
                        col_rim_bot,
                    );
                    r.draw_text(
                        "All  \u{203A}",
                        all_btn,
                        pxf(11.5, scale),
                        FontKind::Medium,
                        Align::Center,
                        col_text,
                        false,
                    );
                    push_clipped_hitbox(
                        &mut new_hitboxes,
                        all_btn,
                        scroll_top,
                        body_bottom,
                        HitAction::JumpToAllApps,
                        None,
                    );

                    let edit_btn = RectF::new(
                        all_btn.x - pxf(78.0, scale),
                        pin_hdr_y,
                        pxf(70.0, scale),
                        pxf(24.0, scale),
                    );
                    let eb_idx = new_hitboxes.len();
                    r.draw_liquid_glass_panel(
                        edit_btn,
                        pxf(8.0, scale),
                        if snap.edit_pins {
                            col_selected_top
                        } else if snap.prev_hover == Some(eb_idx) {
                            col_hover
                        } else {
                            col_card_top
                        },
                        if snap.edit_pins { col_selected_bot } else { col_card_bot },
                        col_sheen_top,
                        if snap.edit_pins { col_accent } else { col_rim_top },
                        col_rim_mid,
                        col_rim_bot,
                    );
                    r.draw_text(
                        if snap.edit_pins { "\u{2713} Done" } else { "\u{270E} Edit" },
                        edit_btn,
                        pxf(11.5, scale),
                        FontKind::Medium,
                        Align::Center,
                        if snap.edit_pins { col_accent } else { col_text },
                        false,
                    );
                    push_clipped_hitbox(
                        &mut new_hitboxes,
                        edit_btn,
                        scroll_top,
                        body_bottom,
                        HitAction::ToggleEditPins,
                        None,
                    );
                }

                let grid_top = pin_hdr_y + pin_hdr_h;
                let icon36 = pxf(34.0, scale);
                let drag_info = snap.pin_dragging.as_ref().map(|(si, x, y, _)| (*si, *x as f32, *y as f32));

                for (i, app) in snap.pinned_apps.iter().enumerate() {
                    let col = (i % cols) as i32;
                    let row = (i / cols) as i32;
                    let trc = RectF::new(
                        pad + col as f32 * tile_w + pxf(3.0, scale),
                        grid_top + row as f32 * tile_h + pxf(3.0, scale),
                        tile_w - pxf(6.0, scale),
                        tile_h - pxf(6.0, scale),
                    );
                    if trc.y + trc.h <= scroll_top || trc.y >= body_bottom {
                        continue;
                    }

                    let mut clipped = trc.to_rect();
                    clipped.top = clipped.top.max(scroll_top.round() as i32);
                    clipped.bottom = clipped.bottom.min(body_bottom.round() as i32);
                    new_pin_slots.push((i, clipped));

                    let tile_idx = new_hitboxes.len();
                    push_clipped_hitbox(
                        &mut new_hitboxes,
                        trc,
                        scroll_top,
                        body_bottom,
                        HitAction::PinnedTile(i, app.clone()),
                        Some(app.clone()),
                    );

                    let is_drag_source = drag_info.map(|(si, _, _)| si == i).unwrap_or(false);
                    let is_drag_target = drag_info
                        .map(|(si, dx, dy)| {
                            si != i && dx >= trc.x && dx < trc.x + trc.w && dy >= trc.y && dy < trc.y + trc.h
                        })
                        .unwrap_or(false);

                    if is_drag_target {
                        r.draw_liquid_glass_panel(
                            trc,
                            pxf(12.0, scale),
                            col_selected_top,
                            col_selected_bot,
                            col_sheen_top,
                            col_accent,
                            col_rim_mid,
                            col_rim_bot,
                        );
                    } else if snap.prev_hover == Some(tile_idx) && !is_drag_source {
                        r.draw_liquid_glass_panel(
                            trc,
                            pxf(12.0, scale),
                            col_hover,
                            col_card_bot,
                            col_sheen_top,
                            col_rim_top,
                            col_rim_mid,
                            col_rim_bot,
                        );
                    } else if snap.edit_pins && !is_drag_source {
                        r.draw_liquid_glass_panel(
                            trc,
                            pxf(12.0, scale),
                            col_card_top,
                            col_card_bot,
                            col_sheen_top,
                            col_rim_mid,
                            col_rim_bot,
                            col_rim_bot,
                        );
                    }

                    let alpha = if is_drag_source { 0.28 } else { 1.0 };
                    let icon_data = snap.icons.get_or_queue(app, 36);
                    let ix = trc.x + (trc.w - icon36) * 0.5;
                    let iy = trc.y + pxf(12.0, scale);
                    draw_icon_d2d(r, icon_data, RectF::new(ix, iy, icon36, icon36), alpha);

                    r.draw_text(
                        &app.name,
                        RectF::new(
                            trc.x + pxf(4.0, scale),
                            trc.y + pxf(52.0, scale),
                            trc.w - pxf(8.0, scale),
                            pxf(28.0, scale),
                        ),
                        pxf(11.5, scale),
                        FontKind::Regular,
                        Align::Center,
                        if is_drag_source { col_muted } else { col_text },
                        true,
                    );

                    if snap.edit_pins && !is_drag_source {
                        let bsz = pxf(20.0, scale);
                        let brc = RectF::new(trc.x + trc.w - bsz - pxf(4.0, scale), trc.y + pxf(4.0, scale), bsz, bsz);
                        let x_idx = push_clipped_hitbox(
                            &mut new_hitboxes,
                            brc,
                            scroll_top,
                            body_bottom,
                            HitAction::UnpinApp(app.name.clone()),
                            None,
                        );
                        r.fill_rounded_rect(
                            brc,
                            bsz * 0.5,
                            if snap.prev_hover == Some(x_idx) { col_danger } else { col_badge_bg },
                        );
                        r.stroke_rounded_rect(brc, bsz * 0.5, col_hairline, 1.0);
                        r.draw_text(
                            "\u{00D7}",
                            brc,
                            pxf(13.0, scale),
                            FontKind::SemiBold,
                            Align::Center,
                            col_text,
                            false,
                        );
                    }
                }

                if add_tile_count == 1 {
                    let i = snap.pinned_apps.len();
                    let col = (i % cols) as i32;
                    let row = (i / cols) as i32;
                    let trc = RectF::new(
                        pad + col as f32 * tile_w + pxf(3.0, scale),
                        grid_top + row as f32 * tile_h + pxf(3.0, scale),
                        tile_w - pxf(6.0, scale),
                        tile_h - pxf(6.0, scale),
                    );
                    if trc.y + trc.h > scroll_top && trc.y < body_bottom {
                        let add_idx = new_hitboxes.len();
                        r.draw_liquid_glass_panel(
                            trc,
                            pxf(12.0, scale),
                            if snap.prev_hover == Some(add_idx) { col_hover } else { col_card_top },
                            col_card_bot,
                            col_sheen_top,
                            col_accent_soft_border,
                            col_rim_mid,
                            col_rim_bot,
                        );
                        r.draw_text(
                            "\u{E710}",
                            RectF::new(trc.x, trc.y + pxf(14.0, scale), trc.w, pxf(28.0, scale)),
                            pxf(18.0, scale),
                            FontKind::Glyph,
                            Align::Center,
                            col_accent,
                            false,
                        );
                        r.draw_text(
                            "Pin apps",
                            RectF::new(trc.x + pxf(4.0, scale), trc.y + pxf(50.0, scale), trc.w - pxf(8.0, scale), pxf(24.0, scale)),
                            pxf(11.5, scale),
                            FontKind::Medium,
                            Align::Center,
                            col_accent,
                            true,
                        );
                        push_clipped_hitbox(
                            &mut new_hitboxes,
                            trc,
                            scroll_top,
                            body_bottom,
                            HitAction::JumpToAllApps,
                            None,
                        );
                    }
                }

                // --- Section B: Recently installed (hidden when empty) ---
                if has_recent {
                    let rec_hdr_y = grid_top + pin_grid_h + gap_sec;
                    let rec_top = rec_hdr_y + rec_hdr_h;
                    let rec_area_rc = RectF::new(pad, rec_hdr_y, grid_w, rec_hdr_h + rec_grid_h);
                    let _ = push_clipped_hitbox(
                        &mut new_hitboxes,
                        rec_area_rc,
                        scroll_top,
                        body_bottom,
                        HitAction::RecentlyInstalledArea,
                        None,
                    );
                    if rec_hdr_y + rec_hdr_h > scroll_top && rec_hdr_y < body_bottom {
                        r.draw_text(
                            "Recently installed",
                            RectF::new(pad + pxf(4.0, scale), rec_hdr_y, content_right - pad, pxf(24.0, scale)),
                            pxf(14.5, scale),
                            FontKind::SemiBold,
                            Align::Left,
                            col_text,
                            false,
                        );
                    }

                    let rec_col_w = grid_w / 2.0;
                    let icon28 = pxf(26.0, scale);
                    for (i, item) in snap.recently_installed.iter().enumerate() {
                        let col = (i as i32) % 2;
                        let row = (i as i32) / 2;
                        let rrc = RectF::new(
                            pad + col as f32 * rec_col_w,
                            rec_top + row as f32 * rec_row_h,
                            rec_col_w - pxf(8.0, scale),
                            rec_row_h - pxf(4.0, scale),
                        );
                        if rrc.y + rrc.h <= scroll_top || rrc.y >= body_bottom {
                            continue;
                        }
                        let h_idx = push_clipped_hitbox(
                            &mut new_hitboxes,
                            rrc,
                            scroll_top,
                            body_bottom,
                            HitAction::LaunchEntry(item.clone()),
                            Some(item.clone()),
                        );
                        new_hitboxes[h_idx].in_recently_installed = true;
                        if snap.prev_hover == Some(h_idx) {
                            r.draw_liquid_glass_panel(
                                rrc,
                                pxf(10.0, scale),
                                col_hover,
                                col_card_bot,
                                col_sheen_top,
                                col_rim_top,
                                col_rim_mid,
                                col_rim_bot,
                            );
                        }
                        let icon_data = if item.kind == EntryKind::Dir {
                            snap.icons.get_or_queue_path(&item.launch_target, 28)
                        } else {
                            snap.icons.get_or_queue(item, 28)
                        };
                        draw_icon_d2d(
                            r,
                            icon_data,
                            RectF::new(
                                rrc.x + pxf(10.0, scale),
                                rrc.y + (rrc.h - icon28) * 0.5,
                                icon28,
                                icon28,
                            ),
                            1.0,
                        );
                        r.draw_text(
                            &item.name,
                            RectF::new(
                                rrc.x + pxf(46.0, scale),
                                rrc.y + pxf(7.0, scale),
                                rrc.w - pxf(54.0, scale),
                                pxf(19.0, scale),
                            ),
                            pxf(12.5, scale),
                            FontKind::Medium,
                            Align::Left,
                            col_text,
                            true,
                        );
                        r.draw_text(
                            &item.subtitle,
                            RectF::new(
                                rrc.x + pxf(46.0, scale),
                                rrc.y + pxf(26.0, scale),
                                rrc.w - pxf(54.0, scale),
                                pxf(18.0, scale),
                            ),
                            pxf(11.0, scale),
                            FontKind::Regular,
                            Align::Left,
                            col_muted,
                            true,
                        );
                    }
                }

                // --- Section C: All Apps (scrollable inline below Recently installed) ---
                let all_hdr_y = origin_y + all_apps_rel_y;
                if all_hdr_y - pxf(8.0, scale) > scroll_top && all_hdr_y < body_bottom {
                    r.draw_line(
                        pad,
                        all_hdr_y - pxf(8.0, scale),
                        content_right,
                        all_hdr_y - pxf(8.0, scale),
                        col_hairline,
                        1.0,
                    );
                }
                if all_hdr_y + all_hdr_h > scroll_top && all_hdr_y < body_bottom {
                    r.draw_text(
                        "All apps",
                        RectF::new(pad + pxf(4.0, scale), all_hdr_y, pxf(180.0, scale), pxf(24.0, scale)),
                        pxf(14.5, scale),
                        FontKind::SemiBold,
                        Align::Left,
                        col_text,
                        false,
                    );
                    let top_btn = RectF::new(
                        content_right - pxf(68.0, scale),
                        all_hdr_y,
                        pxf(68.0, scale),
                        pxf(24.0, scale),
                    );
                    let mut next_hdr_right = top_btn.x - pxf(6.0, scale);
                    if snap.hidden_apps_count > 0 {
                        let count_txt = snap.hidden_apps_count.to_string();
                        let cw = r.measure_text_width(&count_txt, pxf(11.0, scale), FontKind::Medium);
                        let eye_w = (pxf(28.0, scale) + cw + pxf(10.0, scale)).max(pxf(50.0, scale));
                        let eye_btn = RectF::new(
                            next_hdr_right - eye_w,
                            all_hdr_y,
                            eye_w,
                            pxf(24.0, scale),
                        );
                        next_hdr_right = eye_btn.x - pxf(6.0, scale);
                        let eye_idx = push_clipped_hitbox(
                            &mut new_hitboxes,
                            eye_btn,
                            scroll_top,
                            body_bottom,
                            HitAction::ToggleHiddenApps,
                            None,
                        );
                        let hovered = snap.prev_hover == Some(eye_idx);
                        let active = snap.show_hidden_apps;
                        r.draw_liquid_glass_panel(
                            eye_btn,
                            pxf(8.0, scale),
                            if active {
                                col_selected_top
                            } else if hovered {
                                col_hover
                            } else {
                                col_card_top
                            },
                            if active { col_selected_bot } else { col_card_bot },
                            col_sheen_top,
                            if active { col_accent_border } else { col_rim_top },
                            col_rim_mid,
                            col_rim_bot,
                        );
                        let fg = if active { col_accent } else { col_muted };
                        let eye_glyph = if active { "\u{E890}" } else { "\u{ED1A}" };
                        r.draw_text(
                            eye_glyph,
                            RectF::new(eye_btn.x + pxf(6.0, scale), eye_btn.y, pxf(18.0, scale), eye_btn.h),
                            pxf(12.0, scale),
                            FontKind::Glyph,
                            Align::Center,
                            fg,
                            false,
                        );
                        r.draw_text(
                            &count_txt,
                            RectF::new(
                                eye_btn.x + pxf(24.0, scale),
                                eye_btn.y,
                                eye_btn.w - pxf(30.0, scale),
                                eye_btn.h,
                            ),
                            pxf(11.0, scale),
                            FontKind::Medium,
                            Align::Center,
                            fg,
                            false,
                        );
                    }
                    let new_folder_w = pxf(78.0, scale);
                    let nf_btn = RectF::new(
                        next_hdr_right - new_folder_w,
                        all_hdr_y,
                        new_folder_w,
                        pxf(24.0, scale),
                    );
                    let nf_idx = push_clipped_hitbox(
                        &mut new_hitboxes,
                        nf_btn,
                        scroll_top,
                        body_bottom,
                        HitAction::CreateAppFolder,
                        None,
                    );
                    r.draw_liquid_glass_panel(
                        nf_btn,
                        pxf(8.0, scale),
                        if snap.prev_hover == Some(nf_idx) { col_hover } else { col_card_top },
                        col_card_bot,
                        col_sheen_top,
                        if snap.prev_hover == Some(nf_idx) { col_accent_border } else { col_rim_top },
                        col_rim_mid,
                        col_rim_bot,
                    );
                    r.draw_text(
                        "+ Folder",
                        nf_btn,
                        pxf(11.5, scale),
                        FontKind::Medium,
                        Align::Center,
                        col_text,
                        false,
                    );
                    let tb_idx = push_clipped_hitbox(
                        &mut new_hitboxes,
                        top_btn,
                        scroll_top,
                        body_bottom,
                        HitAction::ScrollToTop,
                        None,
                    );
                    r.draw_liquid_glass_panel(
                        top_btn,
                        pxf(8.0, scale),
                        if snap.prev_hover == Some(tb_idx) { col_hover } else { col_card_top },
                        col_card_bot,
                        col_sheen_top,
                        col_rim_top,
                        col_rim_mid,
                        col_rim_bot,
                    );
                    r.draw_text(
                        "\u{2191} Top",
                        top_btn,
                        pxf(11.5, scale),
                        FontKind::Medium,
                        Align::Center,
                        col_text,
                        false,
                    );
                }

                let list_top = all_hdr_y + all_hdr_h;
                let icon20 = pxf(20.0, scale);
                let drag_pt = snap.all_apps_dragging.as_ref().map(|(e, mx, my)| (&e.name, *mx as f32, *my as f32));
                let mut cur_y = list_top;
                for row in &snap.all_apps_rows {
                    let row_h = all_apps_row_height(row, scale);
                    let y = cur_y;
                    cur_y += row_h;
                    if y >= body_bottom {
                        break;
                    }
                    if y + row_h <= scroll_top {
                        continue;
                    }
                    let rrc = RectF::new(pad, y, grid_w, row_h);
                    match row {
                        AllAppsRow::FolderHeader {
                            id,
                            name,
                            app_count,
                            preview_apps,
                            expanded,
                        } => {
                            let is_drop_hover = drag_pt
                                .map(|(_, mx, my)| {
                                    mx >= rrc.x && mx < rrc.x + rrc.w && my >= rrc.y && my < rrc.y + rrc.h
                                })
                                .unwrap_or(false);
                            let hdr_idx = push_clipped_hitbox(
                                &mut new_hitboxes,
                                rrc,
                                scroll_top,
                                body_bottom,
                                HitAction::ToggleAppFolder(id.clone()),
                                None,
                            );
                            new_hitboxes[hdr_idx].context_folder_id = Some(id.clone());
                            let clipped = new_hitboxes[hdr_idx].rect;
                            if clipped.bottom > clipped.top && clipped.right > clipped.left {
                                new_folder_drops.push((id.clone(), clipped));
                            }

                            let hovered = snap.prev_hover == Some(hdr_idx);
                            if is_drop_hover {
                                r.fill_rounded_rect(rrc, pxf(9.0, scale), col_selected_top);
                                r.stroke_rounded_rect(rrc, pxf(9.0, scale), col_accent, 1.5);
                            } else if hovered {
                                r.fill_rounded_rect(rrc, pxf(9.0, scale), col_hover);
                            } else {
                                r.fill_rounded_rect(rrc, pxf(9.0, scale), col_card);
                                r.stroke_rounded_rect(rrc, pxf(9.0, scale), col_hairline, 1.0);
                            }

                            // 28x28 rounded mini-icon preview box (2x2 grid or empty folder glyph)
                            let box_sz = pxf(28.0, scale);
                            let box_rc = RectF::new(
                                rrc.x + pxf(8.0, scale),
                                rrc.y + (rrc.h - box_sz) * 0.5,
                                box_sz,
                                box_sz,
                            );
                            r.fill_rounded_rect(box_rc, pxf(7.0, scale), col_selected_top);
                            r.stroke_rounded_rect(box_rc, pxf(7.0, scale), col_hairline, 1.0);
                            if preview_apps.is_empty() {
                                r.draw_text(
                                    "\u{E8B7}",
                                    box_rc,
                                    pxf(14.0, scale),
                                    FontKind::Glyph,
                                    Align::Center,
                                    col_accent,
                                    false,
                                );
                            } else {
                                let cell = pxf(10.0, scale);
                                let gap = pxf(2.0, scale);
                                let gx0 = box_rc.x + (box_sz - (cell * 2.0 + gap)) * 0.5;
                                let gy0 = box_rc.y + (box_sz - (cell * 2.0 + gap)) * 0.5;
                                for (i, papp) in preview_apps.iter().take(4).enumerate() {
                                    let cx = gx0 + (i % 2) as f32 * (cell + gap);
                                    let cy = gy0 + (i / 2) as f32 * (cell + gap);
                                    draw_icon_d2d(
                                        r,
                                        snap.icons.get_or_queue(papp, 16),
                                        RectF::new(cx, cy, cell, cell),
                                        1.0,
                                    );
                                }
                            }

                            let text_x = rrc.x + pxf(44.0, scale);
                            let chev_rc = RectF::new(
                                rrc.x + rrc.w - pxf(30.0, scale),
                                rrc.y,
                                pxf(24.0, scale),
                                rrc.h,
                            );
                            if let Some((rid, draft)) = &snap.renaming_folder {
                                if rid == id {
                                    let edit_w = (chev_rc.x - text_x - pxf(82.0, scale)).max(pxf(110.0, scale));
                                    let edit_rc = RectF::new(
                                        text_x,
                                        rrc.y + pxf(8.0, scale),
                                        edit_w,
                                        rrc.h - pxf(16.0, scale),
                                    );
                                    r.fill_rounded_rect(edit_rc, pxf(6.0, scale), col_glass_bot);
                                    r.stroke_rounded_rect(edit_rc, pxf(6.0, scale), col_accent, 1.5);
                                    let caret_txt = format!("{draft}|");
                                    r.draw_text(
                                        &caret_txt,
                                        RectF::new(
                                            edit_rc.x + pxf(8.0, scale),
                                            edit_rc.y,
                                            edit_rc.w - pxf(14.0, scale),
                                            edit_rc.h,
                                        ),
                                        pxf(12.5, scale),
                                        FontKind::SemiBold,
                                        Align::Left,
                                        col_text,
                                        true,
                                    );
                                    r.draw_text(
                                        "Enter to save",
                                        RectF::new(
                                            edit_rc.x + edit_rc.w + pxf(8.0, scale),
                                            rrc.y,
                                            pxf(74.0, scale),
                                            rrc.h,
                                        ),
                                        pxf(10.5, scale),
                                        FontKind::Regular,
                                        Align::Left,
                                        col_muted,
                                        false,
                                    );
                                } else {
                                    r.draw_text(
                                        name,
                                        RectF::new(
                                            text_x,
                                            rrc.y,
                                            (chev_rc.x - text_x - pxf(42.0, scale)).max(40.0),
                                            rrc.h,
                                        ),
                                        pxf(13.0, scale),
                                        FontKind::SemiBold,
                                        Align::Left,
                                        col_text,
                                        true,
                                    );
                                    let cnt = app_count.to_string();
                                    let badge_rc = RectF::new(
                                        chev_rc.x - pxf(30.0, scale),
                                        rrc.y + (rrc.h - pxf(18.0, scale)) * 0.5,
                                        pxf(24.0, scale),
                                        pxf(18.0, scale),
                                    );
                                    r.fill_rounded_rect(badge_rc, pxf(9.0, scale), col_card);
                                    r.draw_text(
                                        &cnt,
                                        badge_rc,
                                        pxf(10.5, scale),
                                        FontKind::Medium,
                                        Align::Center,
                                        col_muted,
                                        false,
                                    );
                                }
                            } else {
                                r.draw_text(
                                    name,
                                    RectF::new(
                                        text_x,
                                        rrc.y,
                                        (chev_rc.x - text_x - pxf(42.0, scale)).max(40.0),
                                        rrc.h,
                                    ),
                                    pxf(13.0, scale),
                                    FontKind::SemiBold,
                                    Align::Left,
                                    col_text,
                                    true,
                                );
                                let cnt = app_count.to_string();
                                let badge_rc = RectF::new(
                                    chev_rc.x - pxf(30.0, scale),
                                    rrc.y + (rrc.h - pxf(18.0, scale)) * 0.5,
                                    pxf(24.0, scale),
                                    pxf(18.0, scale),
                                );
                                r.fill_rounded_rect(badge_rc, pxf(9.0, scale), col_card);
                                r.draw_text(
                                    &cnt,
                                    badge_rc,
                                    pxf(10.5, scale),
                                    FontKind::Medium,
                                    Align::Center,
                                    col_muted,
                                    false,
                                );
                            }
                            r.draw_text(
                                if *expanded { "\u{E70D}" } else { "\u{E76C}" },
                                chev_rc,
                                pxf(10.5, scale),
                                FontKind::Glyph,
                                Align::Center,
                                col_muted,
                                false,
                            );
                        }
                        AllAppsRow::FolderEmptyHint => {
                            let gx = rrc.x + pxf(21.0, scale);
                            r.draw_line(gx, rrc.y, gx, rrc.y + rrc.h, col_accent_border, 1.5);
                            r.draw_text(
                                "Drag apps here or right-click any app to add",
                                RectF::new(
                                    rrc.x + pxf(34.0, scale),
                                    rrc.y,
                                    rrc.w - pxf(40.0, scale),
                                    rrc.h,
                                ),
                                pxf(11.0, scale),
                                FontKind::Regular,
                                Align::Left,
                                col_muted,
                                true,
                            );
                        }
                        AllAppsRow::FolderApp { entry: app } => {
                            let gx = rrc.x + pxf(21.0, scale);
                            r.draw_line(gx, rrc.y, gx, rrc.y + rrc.h, col_accent_border, 1.5);
                            let indent_rc = RectF::new(
                                rrc.x + pxf(28.0, scale),
                                rrc.y,
                                rrc.w - pxf(28.0, scale),
                                rrc.h,
                            );
                            let is_app_pinned = is_pinned(&snap.pinned_names, &app.name);
                            let btn_sz = pxf(24.0, scale);
                            let rem_rc = RectF::new(
                                indent_rc.x + indent_rc.w - btn_sz - pxf(6.0, scale),
                                indent_rc.y + (indent_rc.h - btn_sz) * 0.5,
                                btn_sz,
                                btn_sz,
                            );
                            let pin_rc = RectF::new(
                                rem_rc.x - btn_sz - pxf(4.0, scale),
                                rem_rc.y,
                                btn_sz,
                                btn_sz,
                            );

                            let row_idx = push_clipped_hitbox(
                                &mut new_hitboxes,
                                indent_rc,
                                scroll_top,
                                body_bottom,
                                HitAction::AllAppsRow(app.clone()),
                                Some(app.clone()),
                            );
                            let pin_hb_idx = push_clipped_hitbox(
                                &mut new_hitboxes,
                                pin_rc,
                                scroll_top,
                                body_bottom,
                                HitAction::TogglePinApp(app.name.clone()),
                                None,
                            );
                            let rem_hb_idx = push_clipped_hitbox(
                                &mut new_hitboxes,
                                rem_rc,
                                scroll_top,
                                body_bottom,
                                HitAction::RemoveFromFolder(app.name.clone()),
                                None,
                            );
                            let row_hovered = snap.prev_hover == Some(row_idx)
                                || snap.prev_hover == Some(pin_hb_idx)
                                || snap.prev_hover == Some(rem_hb_idx);
                            if row_hovered {
                                r.fill_rounded_rect(indent_rc, pxf(8.0, scale), col_hover);
                            }

                            draw_icon_d2d(
                                r,
                                snap.icons.get_or_queue(app, 20),
                                RectF::new(
                                    indent_rc.x + pxf(8.0, scale),
                                    indent_rc.y + (indent_rc.h - icon20) * 0.5,
                                    icon20,
                                    icon20,
                                ),
                                1.0,
                            );
                            r.draw_text(
                                &app.name,
                                RectF::new(
                                    indent_rc.x + pxf(36.0, scale),
                                    indent_rc.y,
                                    indent_rc.w - pxf(104.0, scale),
                                    indent_rc.h,
                                ),
                                pxf(12.5, scale),
                                FontKind::Regular,
                                Align::Left,
                                col_text,
                                true,
                            );
                            if is_app_pinned || row_hovered || snap.edit_pins {
                                let pbg = if is_app_pinned {
                                    col_selected_top
                                } else if snap.prev_hover == Some(pin_hb_idx) {
                                    col_pill_hover
                                } else {
                                    col_card
                                };
                                r.fill_rounded_rect(pin_rc, pxf(7.0, scale), pbg);
                                r.stroke_rounded_rect(
                                    pin_rc,
                                    pxf(7.0, scale),
                                    if is_app_pinned { col_accent } else { col_hairline },
                                    1.0,
                                );
                                r.draw_text(
                                    "\u{E718}",
                                    pin_rc,
                                    pxf(11.5, scale),
                                    FontKind::Glyph,
                                    Align::Center,
                                    if is_app_pinned { col_accent } else { col_muted },
                                    false,
                                );
                            }
                            if row_hovered {
                                let rbg = if snap.prev_hover == Some(rem_hb_idx) {
                                    col_pill_hover
                                } else {
                                    col_card
                                };
                                r.fill_rounded_rect(rem_rc, pxf(7.0, scale), rbg);
                                r.stroke_rounded_rect(rem_rc, pxf(7.0, scale), col_hairline, 1.0);
                                r.draw_text(
                                    "\u{E711}",
                                    rem_rc,
                                    pxf(10.0, scale),
                                    FontKind::Glyph,
                                    Align::Center,
                                    col_muted,
                                    false,
                                );
                            }
                        }
                        AllAppsRow::LetterHeader(letter) => {
                            let ls = letter.to_string();
                            r.draw_text(
                                &ls,
                                RectF::new(rrc.x + pxf(10.0, scale), rrc.y, rrc.w, rrc.h),
                                pxf(12.5, scale),
                                FontKind::SemiBold,
                                Align::Left,
                                col_accent,
                                false,
                            );
                        }
                        AllAppsRow::AppRow(app) => {
                            let is_drop_hover = drag_pt
                                .map(|(dname, mx, my)| {
                                    !dname.eq_ignore_ascii_case(&app.name)
                                        && mx >= rrc.x
                                        && mx < rrc.x + rrc.w
                                        && my >= rrc.y
                                        && my < rrc.y + rrc.h
                                })
                                .unwrap_or(false);
                            let is_app_pinned = is_pinned(&snap.pinned_names, &app.name);
                            let pin_btn_sz = pxf(26.0, scale);
                            let pin_rc = RectF::new(
                                rrc.x + rrc.w - pin_btn_sz - pxf(6.0, scale),
                                rrc.y + (rrc.h - pin_btn_sz) * 0.5,
                                pin_btn_sz,
                                pin_btn_sz,
                            );

                            let row_idx = push_clipped_hitbox(
                                &mut new_hitboxes,
                                rrc,
                                scroll_top,
                                body_bottom,
                                HitAction::AllAppsRow(app.clone()),
                                Some(app.clone()),
                            );
                            let clipped = new_hitboxes[row_idx].rect;
                            if clipped.bottom > clipped.top && clipped.right > clipped.left {
                                new_all_apps_drops.push((app.clone(), clipped));
                            }
                            let pin_hb_idx = push_clipped_hitbox(
                                &mut new_hitboxes,
                                pin_rc,
                                scroll_top,
                                body_bottom,
                                HitAction::TogglePinApp(app.name.clone()),
                                None,
                            );

                            let row_hovered = snap.prev_hover == Some(row_idx)
                                || snap.prev_hover == Some(pin_hb_idx);
                            if is_drop_hover {
                                r.fill_rounded_rect(rrc, pxf(8.0, scale), col_selected_top);
                                r.stroke_rounded_rect(rrc, pxf(8.0, scale), col_accent, 1.5);
                            } else if row_hovered {
                                r.fill_rounded_rect(rrc, pxf(8.0, scale), col_hover);
                            }

                            draw_icon_d2d(
                                r,
                                snap.icons.get_or_queue(app, 20),
                                RectF::new(
                                    rrc.x + pxf(10.0, scale),
                                    rrc.y + (rrc.h - icon20) * 0.5,
                                    icon20,
                                    icon20,
                                ),
                                1.0,
                            );
                            r.draw_text(
                                &app.name,
                                RectF::new(
                                    rrc.x + pxf(40.0, scale),
                                    rrc.y,
                                    rrc.w - pxf(if is_drop_hover { 140.0 } else { 78.0 }, scale),
                                    rrc.h,
                                ),
                                pxf(12.5, scale),
                                FontKind::Regular,
                                Align::Left,
                                col_text,
                                true,
                            );

                            if is_drop_hover {
                                let pill_rc = RectF::new(
                                    rrc.x + rrc.w - pxf(96.0, scale),
                                    rrc.y + (rrc.h - pxf(20.0, scale)) * 0.5,
                                    pxf(88.0, scale),
                                    pxf(20.0, scale),
                                );
                                r.fill_rounded_rect(pill_rc, pxf(10.0, scale), col_accent);
                                r.draw_text(
                                    "Create folder",
                                    pill_rc,
                                    pxf(10.5, scale),
                                    FontKind::SemiBold,
                                    Align::Center,
                                    ColorF::rgba(1.0, 1.0, 1.0, 1.0),
                                    false,
                                );
                            } else if is_app_pinned || row_hovered || snap.edit_pins {
                                let pbg = if is_app_pinned {
                                    col_selected_top
                                } else if snap.prev_hover == Some(pin_hb_idx) {
                                    col_pill_hover
                                } else {
                                    col_card
                                };
                                r.fill_rounded_rect(pin_rc, pxf(8.0, scale), pbg);
                                r.stroke_rounded_rect(
                                    pin_rc,
                                    pxf(8.0, scale),
                                    if is_app_pinned { col_accent } else { col_hairline },
                                    1.0,
                                );
                                r.draw_text(
                                    "\u{E718}",
                                    pin_rc,
                                    pxf(12.5, scale),
                                    FontKind::Glyph,
                                    Align::Center,
                                    if is_app_pinned { col_accent } else { col_muted },
                                    false,
                                );
                            }
                        }
                    }
                }

                r.pop_clip();

                // Draggable Fluent Scrollbar
                if new_start_total_h > new_start_view_h {
                    let track = RectF::new(
                        width - pxf(13.0, scale),
                        scroll_top + pxf(4.0, scale),
                        pxf(9.0, scale),
                        view_h - pxf(8.0, scale),
                    );
                    new_scroll_track = track.to_rect();
                    let sb_idx = new_hitboxes.len();
                    new_hitboxes.push(HitRect {
                        rect: new_scroll_track,
                        action: HitAction::StartScrollbarTrack,
                        context_entry: None,
                        in_recently_installed: false,
    context_folder_id: None,
                    });
                    let thumb_h = ((view_h / new_start_total_h as f32) * track.h)
                        .max(pxf(32.0, scale));
                    let frac = clamped_scroll as f32 / max_scroll.max(1) as f32;
                    let thumb_top = track.y + (track.h - thumb_h) * frac;
                    let thumb_col = if snap.dragging_scrollbar || snap.prev_hover == Some(sb_idx) {
                        col_scrollbar_hover
                    } else {
                        col_scrollbar
                    };
                    r.fill_rounded_rect(
                        RectF::new(track.x + pxf(2.0, scale), thumb_top, pxf(4.5, scale), thumb_h),
                        2.25,
                        thumb_col,
                    );
                }

                // Floating drag ghost pill during tile reorder or folder drag
                let ghost_item = snap
                    .pin_dragging
                    .as_ref()
                    .map(|(_, dx, dy, name)| (*dx, *dy, name.as_str(), None))
                    .or_else(|| {
                        snap.all_apps_dragging
                            .as_ref()
                            .map(|(entry, dx, dy)| (*dx, *dy, entry.name.as_str(), Some(entry)))
                    });
                if let Some((dx, dy, drag_name, drag_entry)) = ghost_item {
                    let extra_w = if drag_entry.is_some() { pxf(24.0, scale) } else { 0.0 };
                    let gw = (r.measure_text_width(drag_name, pxf(12.0, scale), FontKind::Medium)
                        + pxf(24.0, scale)
                        + extra_w)
                        .clamp(pxf(80.0, scale), pxf(210.0, scale));
                    let gh = pxf(30.0, scale);
                    let gx = (dx as f32 + pxf(12.0, scale)).clamp(4.0, width - gw - 4.0);
                    let gy = (dy as f32 - gh * 0.5).clamp(4.0, height - gh - 4.0);
                    let grc = RectF::new(gx, gy, gw, gh);
                    r.draw_liquid_glass_panel(
                        grc,
                        pxf(10.0, scale),
                        col_drag_ghost_bg,
                        col_glass_bot,
                        col_sheen_top,
                        col_accent,
                        col_rim_mid,
                        col_rim_bot,
                    );
                    if let Some(entry) = drag_entry {
                        let ic = pxf(16.0, scale);
                        draw_icon_d2d(
                            r,
                            snap.icons.get_or_queue(entry, 20),
                            RectF::new(grc.x + pxf(8.0, scale), grc.y + (gh - ic) * 0.5, ic, ic),
                            1.0,
                        );
                        r.draw_text(
                            drag_name,
                            RectF::new(
                                grc.x + pxf(28.0, scale),
                                grc.y,
                                grc.w - pxf(36.0, scale),
                                grc.h,
                            ),
                            pxf(12.0, scale),
                            FontKind::Medium,
                            Align::Left,
                            col_text,
                            true,
                        );
                    } else {
                        r.draw_text(
                            drag_name,
                            RectF::new(grc.x + pxf(8.0, scale), grc.y, grc.w - pxf(16.0, scale), grc.h),
                            pxf(12.0, scale),
                            FontKind::Medium,
                            Align::Center,
                            col_text,
                            true,
                        );
                    }
                }
            }
            PanelMode::Search => {
                let tab_y = pxf(72.0, scale);
                let tab_h = pxf(26.0, scale);
                let mut tx = pad;
                let filters = [
                    SearchFilter::All,
                    SearchFilter::Apps,
                    SearchFilter::Documents,
                    SearchFilter::Settings,
                    SearchFilter::Web,
                ];
                for f in filters {
                    let lbl = f.label();
                    let lw = r.measure_text_width(lbl, pxf(11.5, scale), FontKind::Medium);
                    let tw = (lw + pxf(22.0, scale)).max(pxf(46.0, scale));
                    let trc = RectF::new(tx, tab_y, tw, tab_h);
                    let active = snap.search_filter == f;
                    let h_idx = new_hitboxes.len();
                    if active {
                        r.draw_liquid_glass_panel(
                            trc,
                            tab_h * 0.5,
                            col_selected_top,
                            col_selected_bot,
                            col_sheen_top,
                            col_accent_border,
                            col_rim_mid,
                            col_rim_bot,
                        );
                    } else if snap.prev_hover == Some(h_idx) {
                        r.fill_rounded_rect(trc, tab_h * 0.5, col_hover);
                    }
                    r.draw_text(
                        lbl,
                        trc,
                        pxf(11.5, scale),
                        FontKind::Medium,
                        Align::Center,
                        if active { col_text } else { col_muted },
                        false,
                    );
                    new_hitboxes.push(HitRect {
                        rect: trc.to_rect(),
                        action: HitAction::FilterTab(f),
                        context_entry: None,
                        in_recently_installed: false,
    context_folder_id: None,
                    });
                    tx += tw + pxf(6.0, scale);
                }

                let panes_top = tab_y + tab_h + pxf(14.0, scale);
                let left_w = pxf(344.0, scale);
                let right_left = pad + left_w + pxf(16.0, scale);
                let right_w = width - pad - right_left;

                if snap.results.is_empty() {
                    r.draw_text(
                        if snap.search_pending { "Searching…" } else { "No matches found." },
                        RectF::new(pad + pxf(4.0, scale), panes_top + pxf(20.0, scale), width - pad * 2.0, pxf(28.0, scale)),
                        pxf(13.0, scale),
                        FontKind::Regular,
                        Align::Left,
                        col_muted,
                        false,
                    );
                } else {
                    r.draw_text(
                        "Best match",
                        RectF::new(pad + pxf(4.0, scale), panes_top, left_w, pxf(18.0, scale)),
                        pxf(11.5, scale),
                        FontKind::SemiBold,
                        Align::Left,
                        col_muted,
                        false,
                    );

                    let best_item = &snap.results[0];
                    let best = &best_item.entry;
                    let best_rc = RectF::new(pad, panes_top + pxf(22.0, scale), left_w, pxf(64.0, scale));
                    let best_h_idx = new_hitboxes.len();
                    let (best_top, best_bot, best_rim) = if snap.selected_idx == 0 {
                        (col_selected_top, col_selected_bot, col_accent_border)
                    } else if snap.prev_hover == Some(best_h_idx) {
                        (col_hover, col_card_bot, col_rim_top)
                    } else {
                        (col_card_top, col_card_bot, col_rim_top)
                    };
                    r.draw_liquid_glass_panel(
                        best_rc,
                        pxf(12.0, scale),
                        best_top,
                        best_bot,
                        col_sheen_top,
                        best_rim,
                        col_rim_mid,
                        col_rim_bot,
                    );

                    let i32_sz = pxf(32.0, scale);
                    draw_icon_d2d(
                        r,
                        snap.icons.get_or_queue(best, 32),
                        RectF::new(
                            best_rc.x + pxf(12.0, scale),
                            best_rc.y + (best_rc.h - i32_sz) * 0.5,
                            i32_sz,
                            i32_sz,
                        ),
                        1.0,
                    );
                    r.draw_text_highlighted(
                        &best.name,
                        RectF::new(
                            best_rc.x + pxf(54.0, scale),
                            best_rc.y + pxf(11.0, scale),
                            best_rc.w - pxf(64.0, scale),
                            pxf(22.0, scale),
                        ),
                        pxf(14.5, scale),
                        FontKind::SemiBold,
                        Align::Left,
                        col_text,
                        col_accent,
                        &best_item.match_indices,
                        true,
                    );
                    r.draw_text(
                        kind_label(best.kind),
                        RectF::new(
                            best_rc.x + pxf(54.0, scale),
                            best_rc.y + pxf(34.0, scale),
                            best_rc.w - pxf(64.0, scale),
                            pxf(18.0, scale),
                        ),
                        pxf(11.5, scale),
                        FontKind::Regular,
                        Align::Left,
                        col_muted,
                        true,
                    );
                    new_hitboxes.push(HitRect {
                        rect: best_rc.to_rect(),
                        action: HitAction::SelectSearchRow(0),
                        context_entry: Some(best.clone()),
                        in_recently_installed: false,
    context_folder_id: None,
                    });

                    let mut ry = best_rc.y + best_rc.h + pxf(10.0, scale);
                    let row_h = pxf(45.0, scale);
                    let i22 = pxf(22.0, scale);
                    for (idx, item) in snap.results.iter().enumerate().skip(1) {
                        if ry + row_h > body_bottom {
                            break;
                        }
                        let rrc = RectF::new(pad, ry, left_w, row_h);
                        let h_idx = new_hitboxes.len();
                        if idx == snap.selected_idx {
                            r.draw_liquid_glass_panel(
                                rrc,
                                pxf(9.0, scale),
                                col_selected_top,
                                col_selected_bot,
                                col_sheen_top,
                                col_accent_border,
                                col_rim_mid,
                                col_rim_bot,
                            );
                            r.fill_rounded_rect(
                                RectF::new(
                                    rrc.x + pxf(3.0, scale),
                                    rrc.y + pxf(9.0, scale),
                                    pxf(3.0, scale),
                                    row_h - pxf(18.0, scale),
                                ),
                                1.5,
                                col_accent,
                            );
                        } else if snap.prev_hover == Some(h_idx) {
                            r.fill_rounded_rect(rrc, pxf(9.0, scale), col_hover);
                        }
                        draw_icon_d2d(
                            r,
                            snap.icons.get_or_queue(&item.entry, 24),
                            RectF::new(
                                rrc.x + pxf(12.0, scale),
                                rrc.y + (row_h - i22) * 0.5,
                                i22,
                                i22,
                            ),
                            1.0,
                        );
                        r.draw_text_highlighted(
                            &item.entry.name,
                            RectF::new(
                                rrc.x + pxf(44.0, scale),
                                rrc.y + pxf(5.0, scale),
                                rrc.w - pxf(52.0, scale),
                                pxf(19.0, scale),
                            ),
                            pxf(12.5, scale),
                            FontKind::Medium,
                            Align::Left,
                            col_text,
                            col_accent,
                            &item.match_indices,
                            true,
                        );
                        r.draw_text(
                            &item.entry.subtitle,
                            RectF::new(
                                rrc.x + pxf(44.0, scale),
                                rrc.y + pxf(23.0, scale),
                                rrc.w - pxf(52.0, scale),
                                pxf(16.0, scale),
                            ),
                            pxf(11.0, scale),
                            FontKind::Regular,
                            Align::Left,
                            col_muted,
                            true,
                        );
                        new_hitboxes.push(HitRect {
                            rect: rrc.to_rect(),
                            action: HitAction::SelectSearchRow(idx),
                            context_entry: Some(item.entry.clone()),
                            in_recently_installed: false,
    context_folder_id: None,
                        });
                        ry += row_h + pxf(2.0, scale);
                    }

                    if let Some(sel) = snap.results.get(snap.selected_idx) {
                        let entry = &sel.entry;
                        let prev_rc = RectF::new(
                            right_left,
                            panes_top + pxf(22.0, scale),
                            right_w,
                            (body_bottom - pxf(12.0, scale)) - (panes_top + pxf(22.0, scale)),
                        );
                        r.draw_liquid_glass_panel(
                            prev_rc,
                            pxf(14.0, scale),
                            col_card_top,
                            col_card_bot,
                            col_sheen_top,
                            col_rim_top,
                            col_rim_mid,
                            col_rim_bot,
                        );

                        let i48 = pxf(52.0, scale);
                        draw_icon_d2d(
                            r,
                            snap.icons.get_or_queue(entry, 48),
                            RectF::new(
                                prev_rc.x + (prev_rc.w - i48) * 0.5,
                                prev_rc.y + pxf(24.0, scale),
                                i48,
                                i48,
                            ),
                            1.0,
                        );

                        r.draw_text(
                            &entry.name,
                            RectF::new(
                                prev_rc.x + pxf(14.0, scale),
                                prev_rc.y + pxf(86.0, scale),
                                prev_rc.w - pxf(28.0, scale),
                                pxf(24.0, scale),
                            ),
                            pxf(14.5, scale),
                            FontKind::SemiBold,
                            Align::Center,
                            col_text,
                            true,
                        );
                        r.draw_text(
                            kind_label(entry.kind),
                            RectF::new(
                                prev_rc.x + pxf(14.0, scale),
                                prev_rc.y + pxf(110.0, scale),
                                prev_rc.w - pxf(28.0, scale),
                                pxf(18.0, scale),
                            ),
                            pxf(11.5, scale),
                            FontKind::Regular,
                            Align::Center,
                            col_muted,
                            true,
                        );

                        let sep_y = prev_rc.y + pxf(140.0, scale);
                        r.draw_line(
                            prev_rc.x + pxf(14.0, scale),
                            sep_y,
                            prev_rc.x + prev_rc.w - pxf(14.0, scale),
                            sep_y,
                            col_hairline,
                            1.0,
                        );

                        let pinned_now = is_pinned(&snap.pinned_names, &entry.name);
                        let open_lbl = match entry.kind {
                            EntryKind::Clipboard => "Paste",
                            EntryKind::Window => "Switch to window",
                            _ => "Open",
                        };
                        let mut actions = vec![("\u{E8E5}", open_lbl, HitAction::PreviewOpen)];
                        if can_run_as_admin(entry) {
                            actions.push(("\u{E7EF}", "Run as administrator", HitAction::PreviewRunAsAdmin));
                        }
                        if matches!(
                            entry.kind,
                            EntryKind::App | EntryKind::File | EntryKind::Dir | EntryKind::Recent
                        ) {
                            actions.push(("\u{E8B7}", "Open file location", HitAction::PreviewOpenFolder));
                        }
                        let copy_lbl = match entry.kind {
                            EntryKind::Calc => "Copy answer",
                            EntryKind::Clipboard => "Copy text",
                            _ => "Copy path",
                        };
                        actions.push(("\u{E8C8}", copy_lbl, HitAction::PreviewCopyPath));
                        if matches!(entry.kind, EntryKind::App | EntryKind::UwpApp | EntryKind::Action) {
                            actions.push((
                                "\u{E718}",
                                if pinned_now { "Unpin from Start" } else { "Pin to Start" },
                                HitAction::PreviewPinToggle,
                            ));
                        }

                        let mut ay = sep_y + pxf(12.0, scale);
                        let ah = pxf(34.0, scale);
                        for (glyph, lbl, act) in actions {
                            let arc = RectF::new(
                                prev_rc.x + pxf(10.0, scale),
                                ay,
                                prev_rc.w - pxf(20.0, scale),
                                ah,
                            );
                            let h_idx = new_hitboxes.len();
                            if snap.prev_hover == Some(h_idx) {
                                r.fill_rounded_rect(arc, pxf(9.0, scale), col_hover);
                            }
                            r.draw_text(
                                glyph,
                                RectF::new(arc.x + pxf(8.0, scale), arc.y, pxf(22.0, scale), arc.h),
                                pxf(14.0, scale),
                                FontKind::Glyph,
                                Align::Center,
                                col_accent,
                                false,
                            );
                            r.draw_text(
                                lbl,
                                RectF::new(
                                    arc.x + pxf(36.0, scale),
                                    arc.y,
                                    arc.w - pxf(42.0, scale),
                                    arc.h,
                                ),
                                pxf(12.0, scale),
                                FontKind::Regular,
                                Align::Left,
                                col_text,
                                true,
                            );
                            new_hitboxes.push(HitRect {
                                rect: arc.to_rect(),
                                action: act,
                                context_entry: None,
                                in_recently_installed: false,
    context_folder_id: None,
                            });
                            ay += ah + pxf(4.0, scale);
                        }
                    }
                }
            }
            PanelMode::Spotlight => {}
        }

        // 3. Sticky Bottom User & Power Bar (Frosted Glass Strip + Squircle Action Buttons)
        // On-demand RAM sampling ONLY when visible and painting (zero background polling when hidden).
        let mem_status = query_memory_status();
        r.fill_rounded_gradient_v(
            RectF::new(pxf(1.0, scale), body_bottom, width - pxf(2.0, scale), footer_h - pxf(1.0, scale)),
            0.0,
            col_footer.with_alpha(col_footer.a * 0.72),
            col_footer,
        );
        r.draw_line(pxf(14.0, scale), body_bottom, width - pxf(14.0, scale), body_bottom, col_hairline, 1.0);

        let user = std::env::var("USERNAME").unwrap_or_else(|_| "User".to_string());
        let initials: String = user.chars().take(2).collect::<String>().to_uppercase();
        let av_r = pxf(16.0, scale);
        let av_cx = pad + pxf(4.0, scale) + av_r;
        let av_cy = body_bottom + footer_h * 0.5;
        r.fill_circle_gradient_v(av_cx, av_cy, av_r, col_accent, col_accent_deep);
        r.draw_text(
            &initials,
            RectF::new(av_cx - av_r, av_cy - av_r, av_r * 2.0, av_r * 2.0),
            pxf(11.5, scale),
            FontKind::SemiBold,
            Align::Center,
            col_avatar_text,
            false,
        );

        let btn_sz = pxf(36.0, scale);
        let btn_y = body_bottom + (footer_h - btn_sz) * 0.5;
        let footer_btns = [
            ("\u{E7E8}", HitAction::PowerButton),
            ("\u{E712}", HitAction::OptionsMenu),
            ("\u{E713}", HitAction::OpenSettings),
        ];
        let mut bx = width - pad - btn_sz;
        for (glyph, act) in footer_btns {
            let rc = RectF::new(bx, btn_y, btn_sz, btn_sz);
            let h_idx = new_hitboxes.len();
            if snap.prev_hover == Some(h_idx) {
                r.draw_liquid_glass_panel(
                    rc,
                    pxf(10.0, scale),
                    col_hover,
                    col_card_bot,
                    col_sheen_top,
                    col_rim_top,
                    col_rim_mid,
                    col_rim_bot,
                );
            }
            r.draw_text(
                glyph,
                rc,
                pxf(15.0, scale),
                FontKind::Glyph,
                Align::Center,
                col_text,
                false,
            );
            new_hitboxes.push(HitRect {
                rect: rc.to_rect(),
                action: act,
                context_entry: None,
                in_recently_installed: false,
    context_folder_id: None,
            });
            bx -= btn_sz + pxf(6.0, scale);
        }
        let buttons_left = bx + btn_sz + pxf(6.0, scale);

        let user_x = av_cx + av_r + pxf(10.0, scale);
        let user_measured = r.measure_text_width(&user, pxf(13.0, scale), FontKind::Medium);
        let user_w = (user_measured + pxf(4.0, scale)).min(pxf(118.0, scale));
        r.draw_text(
            &user,
            RectF::new(user_x, body_bottom, user_w, footer_h),
            pxf(13.0, scale),
            FontKind::Medium,
            Align::Left,
            col_text,
            true,
        );

        if let Some(ms) = mem_status {
            let total_str = if (ms.total_gb - ms.total_gb.round()).abs() < 0.15 {
                format!("{:.0}", ms.total_gb.round())
            } else {
                format!("{:.1}", ms.total_gb)
            };
            let ram_label = format!("RAM {}% • {:.1}/{} GB", ms.load_pct, ms.used_gb, total_str);
            let ram_text_w = r.measure_text_width(&ram_label, pxf(11.0, scale), FontKind::Medium);
            let pill_w = ram_text_w + pxf(18.0, scale);
            let avail_left = user_x + user_w + pxf(10.0, scale);
            let avail_right = buttons_left - pxf(10.0, scale);
            if avail_right - avail_left >= pill_w {
                let pill_h = pxf(26.0, scale);
                let pill_rc = RectF::new(
                    avail_right - pill_w,
                    body_bottom + (footer_h - pill_h) * 0.5,
                    pill_w,
                    pill_h,
                );
                let h_idx = new_hitboxes.len();
                let hovered = snap.prev_hover == Some(h_idx);
                if ms.load_pct >= 90 {
                    let bg = ColorF::rgb_u8(232, 68, 62, if hovered { 0.28 } else { 0.16 });
                    let border = ColorF::rgb_u8(232, 68, 62, 0.55);
                    let txt_col = if snap.theme_mode == ThemeMode::Light {
                        ColorF::rgb_u8(168, 28, 24, 0.98)
                    } else {
                        ColorF::rgb_u8(255, 196, 192, 0.98)
                    };
                    r.fill_rounded_rect(pill_rc, pill_h * 0.5, bg);
                    r.stroke_rounded_rect(pill_rc, pill_h * 0.5, border, 1.0);
                    r.draw_text(
                        &ram_label,
                        pill_rc,
                        pxf(11.0, scale),
                        FontKind::Medium,
                        Align::Center,
                        txt_col,
                        false,
                    );
                } else if ms.load_pct >= 75 {
                    let bg = ColorF::rgb_u8(252, 185, 65, if hovered { 0.24 } else { 0.14 });
                    let border = ColorF::rgb_u8(252, 185, 65, 0.50);
                    let txt_col = if snap.theme_mode == ThemeMode::Light {
                        ColorF::rgb_u8(146, 86, 8, 0.98)
                    } else {
                        ColorF::rgb_u8(255, 224, 150, 0.98)
                    };
                    r.fill_rounded_rect(pill_rc, pill_h * 0.5, bg);
                    r.stroke_rounded_rect(pill_rc, pill_h * 0.5, border, 1.0);
                    r.draw_text(
                        &ram_label,
                        pill_rc,
                        pxf(11.0, scale),
                        FontKind::Medium,
                        Align::Center,
                        txt_col,
                        false,
                    );
                } else {
                    r.draw_liquid_glass_panel(
                        pill_rc,
                        pill_h * 0.5,
                        if hovered { col_hover } else { col_pill_top },
                        col_pill_bot,
                        col_sheen_top,
                        col_rim_top,
                        col_rim_mid,
                        col_rim_bot,
                    );
                    r.draw_text(
                        &ram_label,
                        pill_rc,
                        pxf(11.0, scale),
                        FontKind::Medium,
                        Align::Center,
                        col_muted,
                        false,
                    );
                }
                new_hitboxes.push(HitRect {
                    rect: pill_rc.to_rect(),
                    action: HitAction::OpenTaskManager,
                    context_entry: None,
                    in_recently_installed: false,
    context_folder_id: None,
                });
            }
        }

        let _ = r.end_draw();
    });

    let mut guard = APP_STATE.lock();
    if let Some(state) = guard.as_mut() {
        state.hitboxes = new_hitboxes;
        state.pin_slot_rects = new_pin_slots;
        state.folder_drop_rects = new_folder_drops;
        state.all_apps_drop_rects = new_all_apps_drops;
        state.start_total_h = new_start_total_h;
        state.start_view_h = new_start_view_h;
        state.start_all_apps_y = new_start_all_apps_y;
        state.scroll_track_rect = new_scroll_track;
        state.start_scroll = clamped_scroll;
    }
}

fn kind_label(kind: EntryKind) -> &'static str {
    match kind {
        EntryKind::App => "Desktop app",
        EntryKind::UwpApp => "App",
        EntryKind::File => "Document / File",
        EntryKind::Dir => "Folder",
        EntryKind::Recent => "Recent file",
        EntryKind::Action => "Windows Settings / Tool",
        EntryKind::Calc => "Calculator",
        EntryKind::Command => "Run command",
        EntryKind::Url => "Web link",
        EntryKind::WebSearch => "Search the web",
        EntryKind::Window => "Open window",
        EntryKind::Clipboard => "Clipboard",
    }
}
