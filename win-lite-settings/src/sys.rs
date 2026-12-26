//! Windows-only process RAM inspection, HKCU startup entries, and sibling binary helpers.

use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::path::{Path, PathBuf};
use win_lite_core::guardian::{snapshot_processes, terminate_pid};
use win_lite_core::win_util::to_wide;
use win_lite_settings::state::{RELEASES_PAGE_URL, SUITE_VERSION};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_FLAG_SECURE,
};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE,
    REG_SZ,
};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT,
    OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::Shell::{SHChangeNotify, ShellExecuteW, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, SW_SHOWNORMAL, WM_CLOSE};

pub const WM_APP_UPDATE_CHECK: u32 = 0x8000 + 42;

#[derive(Debug, Clone)]
pub struct UpdateCheckResult {
    pub tag: String,
    pub html_url: String,
    pub error: Option<String>,
}

struct WinHttpHandle(*mut c_void);

impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const DIR_SHELL_SUBKEY: &str = "Software\\Classes\\Directory\\shell";
const DIR_OPEN_CMD_SUBKEY: &str = "Software\\Classes\\Directory\\shell\\open\\command";
const DRIVE_SHELL_SUBKEY: &str = "Software\\Classes\\Drive\\shell";
const DRIVE_OPEN_CMD_SUBKEY: &str = "Software\\Classes\\Drive\\shell\\open\\command";
const FOLDER_OPEN_CMD_SUBKEY: &str = "Software\\Classes\\Folder\\shell\\open\\command";

fn reg_read_sz(subkey: &str, value_name: Option<&str>) -> Option<String> {
    let subkey_w = to_wide(subkey);
    let name_w = value_name.map(to_wide);
    let name_ptr = name_w
        .as_ref()
        .map(|v| PCWSTR(v.as_ptr()))
        .unwrap_or(PCWSTR::null());
    unsafe {
        let mut hkey = zeroed();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
        .is_err()
        {
            return None;
        }
        let mut needed: u32 = 0;
        let ok = RegQueryValueExW(hkey, name_ptr, None, None, None, Some(&mut needed)).is_ok();
        let out = if ok && needed >= 2 {
            let mut buf = vec![0u8; needed as usize];
            if RegQueryValueExW(
                hkey,
                name_ptr,
                None,
                None,
                Some(buf.as_mut_ptr()),
                Some(&mut needed),
            )
            .is_ok()
            {
                let u16s: Vec<u16> = buf
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .take_while(|&w| w != 0)
                    .collect();
                Some(String::from_utf16_lossy(&u16s))
            } else {
                None
            }
        } else {
            None
        };
        let _ = RegCloseKey(hkey);
        out
    }
}

fn reg_write_sz(subkey: &str, value_name: Option<&str>, data: &str) -> Result<(), String> {
    let subkey_w = to_wide(subkey);
    let name_w = value_name.map(to_wide);
    let name_ptr = name_w
        .as_ref()
        .map(|v| PCWSTR(v.as_ptr()))
        .unwrap_or(PCWSTR::null());
    let data_w = to_wide(data);
    let bytes = unsafe {
        std::slice::from_raw_parts(data_w.as_ptr() as *const u8, data_w.len() * size_of::<u16>())
    };
    unsafe {
        let mut hkey = zeroed();
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        )
        .ok()
        .map_err(|e| format!("RegCreateKeyExW failed: {e}"))?;
        let res = RegSetValueExW(hkey, name_ptr, 0, REG_SZ, Some(bytes)).ok();
        let _ = RegCloseKey(hkey);
        res.map_err(|e| format!("RegSetValueExW failed: {e}"))
    }
}

fn reg_del_value(subkey: &str, value_name: Option<&str>) {
    let subkey_w = to_wide(subkey);
    let name_w = value_name.map(to_wide);
    let name_ptr = name_w
        .as_ref()
        .map(|v| PCWSTR(v.as_ptr()))
        .unwrap_or(PCWSTR::null());
    unsafe {
        let mut hkey = zeroed();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        )
        .is_ok()
        {
            let _ = RegDeleteValueW(hkey, name_ptr);
            let _ = RegCloseKey(hkey);
        }
    }
}

fn reg_del_tree(subkey: &str) {
    let subkey_w = to_wide(subkey);
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(subkey_w.as_ptr()));
    }
}

fn is_winlite_explorer_cmd(cmd: &str) -> bool {
    cmd.to_ascii_lowercase().contains("rust-explorer")
}

/// Returns `true` if Rust Explorer is currently registered as the per-user folder/drive handler.
pub fn is_rust_explorer_default() -> bool {
    reg_read_sz(DIR_OPEN_CMD_SUBKEY, None)
        .map(|c| is_winlite_explorer_cmd(&c))
        .unwrap_or(false)
        || reg_read_sz(DRIVE_OPEN_CMD_SUBKEY, None)
            .map(|c| is_winlite_explorer_cmd(&c))
            .unwrap_or(false)
}

/// Enables or disables Rust Explorer as the HKCU `Directory`/`Drive` handler.
/// Never writes `Folder` (which controls virtual namespaces like Control Panel) and never
/// removes third-party file explorer registrations.
pub fn set_rust_explorer_default(enable: bool) -> Result<(), String> {
    if enable {
        let re_exe = sibling_exe_path("rust-explorer.exe")
            .filter(|p| p.is_file())
            .ok_or_else(|| "rust-explorer.exe not found next to Settings".to_string())?;
        let cmd = format!("\"{}\" \"%1\"", re_exe.to_string_lossy());
        reg_write_sz(DIR_SHELL_SUBKEY, None, "open")?;
        reg_write_sz(DIR_OPEN_CMD_SUBKEY, None, &cmd)?;
        reg_del_value(DIR_OPEN_CMD_SUBKEY, Some("DelegateExecute"));

        reg_write_sz(DRIVE_SHELL_SUBKEY, None, "open")?;
        reg_write_sz(DRIVE_OPEN_CMD_SUBKEY, None, &cmd)?;
        reg_del_value(DRIVE_OPEN_CMD_SUBKEY, Some("DelegateExecute"));

        // Heal legacy poisoned Folder association if it points at rust-explorer.
        if reg_read_sz(FOLDER_OPEN_CMD_SUBKEY, None)
            .is_some_and(|c| is_winlite_explorer_cmd(&c))
        {
            reg_del_tree(FOLDER_OPEN_CMD_SUBKEY);
        }
    } else {
        if reg_read_sz(DIR_OPEN_CMD_SUBKEY, None)
            .is_some_and(|c| is_winlite_explorer_cmd(&c))
        {
            reg_del_tree("Software\\Classes\\Directory\\shell\\open");
            if reg_read_sz(DIR_SHELL_SUBKEY, None)
                .is_some_and(|v| v.eq_ignore_ascii_case("open"))
            {
                reg_del_value(DIR_SHELL_SUBKEY, None);
            }
        }
        if reg_read_sz(DRIVE_OPEN_CMD_SUBKEY, None)
            .is_some_and(|c| is_winlite_explorer_cmd(&c))
        {
            reg_del_tree("Software\\Classes\\Drive\\shell\\open");
            if reg_read_sz(DRIVE_SHELL_SUBKEY, None)
                .is_some_and(|v| v.eq_ignore_ascii_case("open"))
            {
                reg_del_value(DRIVE_SHELL_SUBKEY, None);
            }
        }
        if reg_read_sz(FOLDER_OPEN_CMD_SUBKEY, None)
            .is_some_and(|c| is_winlite_explorer_cmd(&c))
        {
            reg_del_tree(FOLDER_OPEN_CMD_SUBKEY);
        }
    }
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub struct AppRamRow {
    pub name: &'static str,
    pub exe: &'static str,
    pub running: bool,
    pub pid_count: usize,
    pub ws_mb: f64,
    pub priv_mb: f64,
}

const SUITE_TARGETS: &[(&str, &str)] = &[
    ("QuickSearch", "quicksearch.exe"),
    ("Rust Explorer", "rust-explorer.exe"),
    ("Rust Taskbar", "rust-taskbar.exe"),
    ("Win-Lite Settings", "win-lite-settings.exe"),
];

pub fn query_suite_ram() -> Vec<AppRamRow> {
    let procs = snapshot_processes();
    SUITE_TARGETS
        .iter()
        .map(|&(name, exe)| {
            let mut pid_count = 0usize;
            let mut ws_mb = 0.0f64;
            let mut priv_mb = 0.0f64;
            for p in &procs {
                if p.exe_lower == exe {
                    pid_count += 1;
                    unsafe {
                        if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, p.pid) {
                            let mut pmc: PROCESS_MEMORY_COUNTERS = zeroed();
                            pmc.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
                            if GetProcessMemoryInfo(h, &mut pmc, pmc.cb).is_ok() {
                                ws_mb += pmc.WorkingSetSize as f64 / (1024.0 * 1024.0);
                                priv_mb += pmc.PagefileUsage as f64 / (1024.0 * 1024.0);
                            }
                            let _ = CloseHandle(h);
                        }
                    }
                }
            }
            AppRamRow {
                name,
                exe,
                running: pid_count > 0,
                pid_count,
                ws_mb,
                priv_mb,
            }
        })
        .collect()
}

pub fn sibling_exe_path(exe_name: &str) -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|dir| dir.join(exe_name)))
}

pub fn shell_open(hwnd: HWND, target: &str, args: Option<&str>) {
    let verb_w = to_wide("open");
    let target_w = to_wide(target);
    let args_w = args.map(to_wide);
    let args_ptr = args_w
        .as_ref()
        .map(|v| PCWSTR(v.as_ptr()))
        .unwrap_or(PCWSTR::null());
    unsafe {
        let _ = ShellExecuteW(
            hwnd,
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(target_w.as_ptr()),
            args_ptr,
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

pub fn launch_sibling_exe(hwnd: HWND, exe_name: &str, args: Option<&str>) {
    if let Some(path) = sibling_exe_path(exe_name) {
        if path.exists() {
            shell_open(hwnd, &path.to_string_lossy(), args);
        }
    }
}

pub fn restart_sibling_exe(hwnd: HWND, exe_name: &str) {
    let target_lower = exe_name.to_ascii_lowercase();
    for p in snapshot_processes() {
        if p.exe_lower == target_lower {
            let _ = terminate_pid(p.pid);
        }
    }
    let exe_owned = exe_name.to_string();
    let hwnd_raw = hwnd.0 as isize;
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(250));
        launch_sibling_exe(HWND(hwnd_raw as *mut _), &exe_owned, None);
    });
}

pub fn open_path(hwnd: HWND, path: &Path) {
    if path.exists() {
        shell_open(hwnd, &path.to_string_lossy(), None);
    }
}

pub fn clear_quicksearch_cache() -> bool {
    let path = quicksearch::config::Config::index_cache_path();
    if path.exists() {
        std::fs::remove_file(path).is_ok()
    } else {
        true
    }
}

pub fn quit_quicksearch() -> bool {
    let cls_w = to_wide("QuickSearchPopupClass");
    let mut signalled = false;
    unsafe {
        if let Ok(hwnd) = FindWindowW(PCWSTR(cls_w.as_ptr()), PCWSTR::null()) {
            if !hwnd.0.is_null() {
                let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                signalled = true;
            }
        }
    }
    if signalled {
        return true;
    }
    let mut killed = false;
    for p in snapshot_processes() {
        if p.exe_lower == "quicksearch.exe" {
            let _ = terminate_pid(p.pid);
            killed = true;
        }
    }
    killed
}

pub fn reset_explorer_quick_access() -> bool {
    if let Some(path) = rust_explorer::model::quick_access_file_path() {
        if path.exists() {
            return std::fs::remove_file(path).is_ok();
        }
    }
    true
}

pub fn is_run_entry_enabled(value_name: &str) -> bool {
    let subkey_w = to_wide(RUN_SUBKEY);
    let name_w = to_wide(value_name);
    unsafe {
        let mut hkey = zeroed();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
        .is_err()
        {
            return false;
        }
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR(name_w.as_ptr()),
            None,
            None,
            None,
            None,
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        ok
    }
}

pub fn set_run_entry(value_name: &str, exe_name: &str, enable: bool) -> Result<(), String> {
    let subkey_w = to_wide(RUN_SUBKEY);
    let name_w = to_wide(value_name);
    unsafe {
        let mut hkey = zeroed();
        let res = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        );
        if res.is_err() {
            return Err("Failed to open HKCU Run registry key".to_string());
        }
        if enable {
            let Some(path) = sibling_exe_path(exe_name) else {
                let _ = RegCloseKey(hkey);
                return Err(format!("Could not locate {exe_name}"));
            };
            let quoted = format!("\"{}\"", path.to_string_lossy());
            let val_w = to_wide(&quoted);
            let bytes = std::slice::from_raw_parts(
                val_w.as_ptr() as *const u8,
                val_w.len() * size_of::<u16>(),
            );
            let _ = RegSetValueExW(
                hkey,
                PCWSTR(name_w.as_ptr()),
                0,
                REG_SZ,
                Some(bytes),
            );
        } else {
            let _ = RegDeleteValueW(hkey, PCWSTR(name_w.as_ptr()));
        }
        let _ = RegCloseKey(hkey);
    }
    Ok(())
}

/// Checks GitHub Releases API asynchronously using WinHTTP (6s timeouts) and posts a boxed
/// `UpdateCheckResult` via `WM_APP_UPDATE_CHECK`.
pub fn spawn_update_check(hwnd: HWND) {
    let hwnd_raw = hwnd.0 as isize;
    std::thread::spawn(move || {
        let res = fetch_latest_release_blocking();
        let raw = Box::into_raw(Box::new(res));
        unsafe {
            if PostMessageW(
                HWND(hwnd_raw as *mut _),
                WM_APP_UPDATE_CHECK,
                WPARAM(0),
                LPARAM(raw as isize),
            )
            .is_err()
            {
                drop(Box::from_raw(raw));
            }
        }
    });
}

fn fetch_latest_release_blocking() -> UpdateCheckResult {
    let err_res = |msg: String| UpdateCheckResult {
        tag: String::new(),
        html_url: RELEASES_PAGE_URL.to_string(),
        error: Some(msg),
    };

    let ua = to_wide(&format!("Win-Lite-Settings/{SUITE_VERSION}"));
    let host = to_wide("api.github.com");
    let verb = to_wide("GET");
    let path = to_wide("/repos/Watchdogitsme/Win-lite/releases/latest");
    let headers = to_wide("Accept: application/vnd.github+json\r\n");

    let body = unsafe {
        let session = WinHttpHandle(WinHttpOpen(
            PCWSTR(ua.as_ptr()),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ));
        if session.0.is_null() {
            return err_res("Could not open WinHTTP session".to_string());
        }
        let _ = WinHttpSetTimeouts(session.0, 6_000, 6_000, 6_000, 6_000);

        let conn = WinHttpHandle(WinHttpConnect(session.0, PCWSTR(host.as_ptr()), 443, 0));
        if conn.0.is_null() {
            return err_res("Could not connect to api.github.com".to_string());
        }

        let req = WinHttpHandle(WinHttpOpenRequest(
            conn.0,
            PCWSTR(verb.as_ptr()),
            PCWSTR(path.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ));
        if req.0.is_null() {
            return err_res("Could not open HTTPS request".to_string());
        }

        let sent = WinHttpSendRequest(
            req.0,
            Some(&headers[..headers.len() - 1]),
            None,
            0,
            0,
            0,
        );
        if sent.is_err() || WinHttpReceiveResponse(req.0, std::ptr::null_mut()).is_err() {
            return err_res("Update check request failed".to_string());
        }

        let mut bytes: Vec<u8> = Vec::with_capacity(4096);
        loop {
            let mut avail: u32 = 0;
            if WinHttpQueryDataAvailable(req.0, &mut avail).is_err() || avail == 0 {
                break;
            }
            if bytes.len() > 256 * 1024 {
                break;
            }
            let chunk_len = avail.min(16 * 1024) as usize;
            let start = bytes.len();
            bytes.resize(start + chunk_len, 0);
            let mut read: u32 = 0;
            if WinHttpReadData(
                req.0,
                bytes[start..].as_mut_ptr() as *mut c_void,
                chunk_len as u32,
                &mut read,
            )
            .is_err()
            {
                break;
            }
            bytes.truncate(start + read as usize);
            if read == 0 {
                break;
            }
        }
        bytes
    };

    let Ok(val) = serde_json::from_slice::<serde_json::Value>(&body) else {
        return err_res("Invalid response from GitHub".to_string());
    };
    let tag = val
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if tag.is_empty() {
        return err_res("No published release found".to_string());
    }
    let html_url = val
        .get("html_url")
        .and_then(|v| v.as_str())
        .filter(|s| s.starts_with("https://github.com/"))
        .unwrap_or(RELEASES_PAGE_URL)
        .to_string();

    UpdateCheckResult {
        tag,
        html_url,
        error: None,
    }
}

pub fn pick_backup_save_path(hwnd: HWND) -> Option<PathBuf> {
    let filter: Vec<u16> = "Win-Lite Backup (*.json)\0*.json\0All Files (*.*)\0*.*\0\0"
        .encode_utf16()
        .collect();
    let def_ext = to_wide("json");
    let title = to_wide("Export Win-Lite Backup");
    let mut file_buf = [0u16; 1024];
    let default_name = to_wide("win-lite-backup.json");
    let copy_len = default_name.len().min(file_buf.len());
    file_buf[..copy_len].copy_from_slice(&default_name[..copy_len]);

    let mut ofn = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: windows::core::PWSTR(file_buf.as_mut_ptr()),
        nMaxFile: file_buf.len() as u32,
        lpstrTitle: PCWSTR(title.as_ptr()),
        lpstrDefExt: PCWSTR(def_ext.as_ptr()),
        Flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };

    unsafe {
        if GetSaveFileNameW(&mut ofn).as_bool() {
            let end = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
            Some(PathBuf::from(String::from_utf16_lossy(&file_buf[..end])))
        } else {
            None
        }
    }
}

pub fn pick_backup_open_path(hwnd: HWND) -> Option<PathBuf> {
    let filter: Vec<u16> = "Win-Lite Backup (*.json)\0*.json\0All Files (*.*)\0*.*\0\0"
        .encode_utf16()
        .collect();
    let title = to_wide("Import Win-Lite Backup");
    let mut file_buf = [0u16; 1024];

    let mut ofn = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: windows::core::PWSTR(file_buf.as_mut_ptr()),
        nMaxFile: file_buf.len() as u32,
        lpstrTitle: PCWSTR(title.as_ptr()),
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };

    unsafe {
        if GetOpenFileNameW(&mut ofn).as_bool() {
            let end = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
            Some(PathBuf::from(String::from_utf16_lossy(&file_buf[..end])))
        } else {
            None
        }
    }
}
