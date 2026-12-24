//! Native Windows HKCU-only installer and uninstaller engine for Win-Lite.

use crate::bundle::{unpack_bundle, BundledFile, SUITE_BINARIES};
use crate::plan::InstallOptions;
use crate::reg_safety::{open_cleanup, reg_file_is_poisoned, OpenOverride};
use std::fs;
use std::mem::{size_of, zeroed};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use win_lite_core::guardian::{snapshot_processes, terminate_pid};
use win_lite_core::win_util::to_wide;
use windows::core::{Interface, GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, HWND, WIN32_ERROR};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile,
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyW, RegDeleteTreeW, RegDeleteValueW, RegOpenKeyExW,
    RegQueryInfoKeyW, RegQueryValueExW, RegSetValueExW, HKEY_CURRENT_USER, KEY_QUERY_VALUE,
    KEY_SET_VALUE, REG_DWORD, REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Programs, FOLDERID_Startup, IShellLinkW, SHChangeNotify,
    SHGetKnownFolderPath, ShellExecuteW, ShellLink, KF_FLAG_DEFAULT, SHCNE_ASSOCCHANGED,
    SHCNF_FLUSH, SHCNF_IDLIST,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const SEARCH_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Search";
const ADV_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const EXPLORER_POLICY_SUBKEY: &str = r"Software\Policies\Microsoft\Windows\Explorer";
const DIR_QS_SUBKEY: &str = r"Software\Classes\Directory\shell\QuickSearch";
const BG_QS_SUBKEY: &str = r"Software\Classes\Directory\Background\shell\QuickSearch";
// Legacy `Folder` keys are referenced ONLY for cleanup/removal — never write to them because
// `Folder` covers virtual shell namespaces like Control Panel (`::{26EE0668-...}`).
const FOLDER_SUBKEY: &str = r"Software\Classes\Folder";
const FOLDER_SHELL_SUBKEY: &str = r"Software\Classes\Folder\shell";
const FOLDER_OPEN_SUBKEY: &str = r"Software\Classes\Folder\shell\open";
const DIR_SUBKEY: &str = r"Software\Classes\Directory";
const DIR_SHELL_SUBKEY: &str = r"Software\Classes\Directory\shell";
const DIR_OPEN_SUBKEY: &str = r"Software\Classes\Directory\shell\open";
const DRIVE_SUBKEY: &str = r"Software\Classes\Drive";
const DRIVE_SHELL_SUBKEY: &str = r"Software\Classes\Drive\shell";
const DRIVE_OPEN_SUBKEY: &str = r"Software\Classes\Drive\shell\open";
const UNINSTALL_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\WinLite";

const USER_CONFIG_FILES: &[&str] = &[
    "theme.json",
    "custom_theme.json",
    "language.json",
    "window_state.json",
    "quick_access.json",
    "quicksearch.toml",
    "taskbar.toml",
];

#[derive(Debug, Clone)]
pub struct InstallSummary {
    pub bin_dir: PathBuf,
    pub total_bytes: usize,
    pub files_written: usize,
}

#[cfg(has_embedded_payload)]
pub fn embedded_payload() -> Option<&'static [u8]> {
    Some(include_bytes!(concat!(env!("OUT_DIR"), "/payload.bin")))
}

#[cfg(not(has_embedded_payload))]
pub fn embedded_payload() -> Option<&'static [u8]> {
    None
}

/// Validates the embedded `WLBN` payload in memory without modifying disk or registry.
pub fn verify_embedded_bundle() -> Result<Vec<(String, usize, u32)>, String> {
    let blob = embedded_payload()
        .ok_or_else(|| "no embedded payload compiled into this binary".to_string())?;
    let files = unpack_bundle(blob)?;
    for &required in SUITE_BINARIES {
        let found = files.iter().find(|f| f.name == required);
        match found {
            Some(f) if !f.data.is_empty() => {}
            Some(_) => return Err(format!("embedded binary is empty: {required}")),
            None => return Err(format!("missing required embedded binary: {required}")),
        }
    }
    Ok(files
        .into_iter()
        .map(|f| (f.name, f.data.len(), f.crc32))
        .collect())
}

fn load_payload_files() -> Result<Vec<BundledFile>, String> {
    if let Some(blob) = embedded_payload() {
        let files = unpack_bundle(blob)?;
        for &required in SUITE_BINARIES {
            if !files.iter().any(|f| f.name == required && !f.data.is_empty()) {
                return Err(format!("embedded payload is missing {required}"));
            }
        }
        return Ok(files);
    }

    // Dev fallback: read sibling `bin\` next to the setup executable.
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .ok_or_else(|| "could not resolve setup executable directory".to_string())?;
    let mut candidates = vec![exe_dir.clone(), exe_dir.join("bin")];
    if let Some(parent) = exe_dir.parent() {
        candidates.push(parent.join("bin"));
    }
    let bin_dir = candidates
        .into_iter()
        .find(|d| SUITE_BINARIES.iter().all(|name| d.join(name).is_file()))
        .ok_or_else(|| {
            "no embedded payload found and sibling bin/ folder is missing suite binaries"
                .to_string()
        })?;

    let mut files = Vec::with_capacity(SUITE_BINARIES.len());
    for &name in SUITE_BINARIES {
        let p = bin_dir.join(name);
        let data = fs::read(&p).map_err(|e| format!("failed reading {}: {e}", p.display()))?;
        let crc32 = crc32fast::hash(&data);
        files.push(BundledFile {
            name: name.to_string(),
            data,
            crc32,
        });
    }
    Ok(files)
}

fn stop_winlite_processes() {
    let deadline = Instant::now() + Duration::from_millis(2500);
    loop {
        let mut found = false;
        for p in snapshot_processes() {
            if SUITE_BINARIES
                .iter()
                .any(|&b| b.eq_ignore_ascii_case(&p.exe_lower))
            {
                found = true;
                let _ = terminate_pid(p.pid);
            }
        }
        if !found || Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn delete_scheduled_task(task_name: &str) {
    let _ = Command::new("schtasks.exe")
        .args(["/Delete", "/TN", task_name, "/F"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status();
}

fn reg_set_sz(subkey: &str, value_name: Option<&str>, data: &str) -> Result<(), String> {
    let subkey_w = to_wide(subkey);
    let name_w = value_name.map(to_wide);
    let data_w = to_wide(data);
    unsafe {
        let mut hkey = zeroed();
        let st = RegCreateKeyExW(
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
        if st.is_err() {
            return Err(format!("RegCreateKeyExW failed for HKCU\\{subkey}: {st:?}"));
        }
        let name_ptr = name_w
            .as_ref()
            .map(|v| PCWSTR(v.as_ptr()))
            .unwrap_or(PCWSTR::null());
        let bytes =
            std::slice::from_raw_parts(data_w.as_ptr() as *const u8, data_w.len() * size_of::<u16>());
        let set_st = RegSetValueExW(hkey, name_ptr, 0, REG_SZ, Some(bytes));
        let _ = RegCloseKey(hkey);
        if set_st.is_err() {
            return Err(format!("RegSetValueExW failed for HKCU\\{subkey}: {set_st:?}"));
        }
    }
    Ok(())
}

fn reg_set_dword(subkey: &str, value_name: &str, value: u32) -> Result<(), String> {
    let subkey_w = to_wide(subkey);
    let name_w = to_wide(value_name);
    let bytes = value.to_le_bytes();
    unsafe {
        let mut hkey = zeroed();
        let st = RegCreateKeyExW(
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
        if st.is_err() {
            return Err(format!("RegCreateKeyExW failed for HKCU\\{subkey}: {st:?}"));
        }
        let set_st = RegSetValueExW(
            hkey,
            PCWSTR(name_w.as_ptr()),
            0,
            REG_DWORD,
            Some(&bytes),
        );
        let _ = RegCloseKey(hkey);
        if set_st.is_err() {
            return Err(format!(
                "RegSetValueExW DWORD failed for HKCU\\{subkey}\\{value_name}: {set_st:?}"
            ));
        }
    }
    Ok(())
}

fn registry_missing(status: WIN32_ERROR) -> bool {
    status == ERROR_FILE_NOT_FOUND || status == ERROR_PATH_NOT_FOUND
}

fn reg_key_exists(subkey: &str) -> Result<bool, String> {
    let subkey_w = to_wide(subkey);
    unsafe {
        let mut hkey = zeroed();
        let status = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        );
        if status.is_ok() {
            let _ = RegCloseKey(hkey);
            Ok(true)
        } else if registry_missing(status) {
            Ok(false)
        } else {
            Err(format!("Could not read HKCU\\{subkey}: {status:?}"))
        }
    }
}

fn reg_read_sz(subkey: &str, value_name: Option<&str>) -> Result<Option<String>, String> {
    let subkey_w = to_wide(subkey);
    let name_w = value_name.map(to_wide);
    let name_ptr = name_w
        .as_ref()
        .map(|v| PCWSTR(v.as_ptr()))
        .unwrap_or(PCWSTR::null());
    unsafe {
        let mut hkey = zeroed();
        let status = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        );
        if registry_missing(status) {
            return Ok(None);
        }
        if status.is_err() {
            return Err(format!("Could not read HKCU\\{subkey}: {status:?}"));
        }
        let result = (|| {
            let mut bytes_sz = 0u32;
            let mut rtype = REG_SZ;
            let status = RegQueryValueExW(
                hkey,
                name_ptr,
                None,
                Some(&mut rtype),
                None,
                Some(&mut bytes_sz),
            );
            if registry_missing(status) {
                return Ok(None);
            }
            if status.is_err() {
                return Err(format!("Could not query HKCU\\{subkey}: {status:?}"));
            }
            // An unexpected type is not an executable or delegate registration.
            if rtype != REG_SZ && rtype != REG_EXPAND_SZ {
                return Ok(None);
            }
            if bytes_sz == 0 {
                return Ok(Some(String::new()));
            }
            let u16_cap = (bytes_sz as usize + 1) / size_of::<u16>();
            let mut buf = vec![0u16; u16_cap];
            let status = RegQueryValueExW(
                hkey,
                name_ptr,
                None,
                Some(&mut rtype),
                Some(buf.as_mut_ptr() as *mut u8),
                Some(&mut bytes_sz),
            );
            if registry_missing(status) {
                return Ok(None);
            }
            if status.is_err() {
                return Err(format!("Could not query HKCU\\{subkey}: {status:?}"));
            }
            if rtype != REG_SZ && rtype != REG_EXPAND_SZ {
                return Ok(None);
            }
            let u16_len = (bytes_sz as usize / size_of::<u16>()).min(buf.len());
            let nul = buf[..u16_len]
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(u16_len);
            Ok(Some(String::from_utf16_lossy(&buf[..nul])))
        })();
        let _ = RegCloseKey(hkey);
        result
    }
}

fn reg_delete_value(subkey: &str, value_name: &str) {
    let subkey_w = to_wide(subkey);
    let name_w = to_wide(value_name);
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
            let _ = RegDeleteValueW(hkey, PCWSTR(name_w.as_ptr()));
            let _ = RegCloseKey(hkey);
        }
    }
}

fn reg_delete_default_value(subkey: &str) {
    let subkey_w = to_wide(subkey);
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
            let default_value = to_wide("");
            let _ = RegDeleteValueW(hkey, PCWSTR(default_value.as_ptr()));
            let _ = RegCloseKey(hkey);
        }
    }
}

fn reg_delete_tree(subkey: &str) {
    let subkey_w = to_wide(subkey);
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(subkey_w.as_ptr()));
    }
}

fn reg_delete_empty_key(subkey: &str) {
    let subkey_w = to_wide(subkey);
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
            return;
        }
        let mut subkeys = 0u32;
        let mut values = 0u32;
        let ok = RegQueryInfoKeyW(
            hkey,
            PWSTR::null(),
            None,
            None,
            Some(&mut subkeys),
            None,
            None,
            Some(&mut values),
            None,
            None,
            None,
            None,
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if ok && subkeys == 0 && values == 0 {
            let _ = RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(subkey_w.as_ptr()));
        }
    }
}

fn extract_cmd_executable(cmd: &str) -> &str {
    let trimmed = cmd.trim();
    if let Some(rest) = trimmed.strip_prefix('"') {
        rest.split('"').next().unwrap_or("")
    } else {
        trimmed.split_whitespace().next().unwrap_or("")
    }
}

/// Match the documented manual recovery and verify the native deletion actually
/// took effect before removing the executables. The reg.exe fallback uses only
/// the same exact HKCU key/value and never touches HKLM or the rest of a class.
fn reg_delete_fallback(subkey: &str, default_only: bool) {
    let mut command = Command::new("reg.exe");
    command.args(["delete", &format!(r"HKCU\{subkey}")]);
    if default_only {
        command.arg("/ve");
    }
    let _ = command
        .arg("/f")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status();
}

fn cleanup_open_assoc(root: &str, shell: &str, open: &str) -> Result<(), String> {
    let cmd_key = format!(r"{open}\command");
    let default_verb = reg_read_sz(shell, None)?;
    let command = reg_read_sz(&cmd_key, None)?;
    let delegate = reg_read_sz(&cmd_key, Some("DelegateExecute"))?;
    let command_executable_missing = command.as_deref().is_some_and(|cmd| {
        let exe = extract_cmd_executable(cmd);
        // Do not mistake PATH-resolved executables or environment variables for
        // missing files, and never probe UNC network paths over SMB.
        !exe.is_empty()
            && Path::new(exe).is_absolute()
            && !exe.starts_with(r"\\")
            && !exe.starts_with("//")
            && !exe.contains('%')
            && !Path::new(exe).exists()
    });
    let has_other_handler = reg_read_sz(open, Some("ExplorerCommandHandler"))?
        .is_some_and(|v| !v.trim().is_empty())
        || reg_read_sz(open, Some("SubCommands"))?.is_some_and(|v| !v.trim().is_empty())
        || reg_read_sz(open, Some("ExtendedSubCommandsKey"))?.is_some_and(|v| !v.trim().is_empty())
        || reg_read_sz(&format!(r"{open}\DropTarget"), Some("CLSID"))?
            .is_some_and(|v| !v.trim().is_empty())
        || reg_key_exists(&format!(r"{open}\shell"))?
        || reg_key_exists(&format!(r"{open}\ddeexec"))?;
    let cleanup = open_cleanup(&OpenOverride {
        default_verb: default_verb.as_deref(),
        open_exists: reg_key_exists(open)?,
        command_exists: reg_key_exists(&cmd_key)?,
        command: command.as_deref(),
        delegate: delegate.as_deref(),
        other_handler: has_other_handler,
        command_executable_missing,
    });
    if cleanup.remove_open {
        reg_delete_tree(open);
        if reg_key_exists(open)? {
            reg_delete_fallback(open, false);
        }
        if reg_key_exists(open)? {
            return Err(format!(
                "Unable to restore Explorer: HKCU\\{open} still exists. Win-Lite files have been kept."
            ));
        }
    }
    if cleanup.remove_default_verb {
        let is_open = || -> Result<bool, String> {
            Ok(reg_read_sz(shell, None)?.is_some_and(|v| v.eq_ignore_ascii_case("open")))
        };
        if is_open()? {
            reg_delete_default_value(shell);
        }
        if is_open()? {
            reg_delete_fallback(shell, true);
        }
        if is_open()? {
            return Err(format!(
                "Unable to restore Explorer: HKCU\\{shell} still selects open. Win-Lite files have been kept."
            ));
        }
    }
    if cleanup.remove_open || cleanup.remove_default_verb {
        reg_delete_empty_key(shell);
        reg_delete_empty_key(root);
    }
    Ok(())
}

fn cleanup_legacy_folder_assoc() -> Result<(), String> {
    cleanup_open_assoc(FOLDER_SUBKEY, FOLDER_SHELL_SUBKEY, FOLDER_OPEN_SUBKEY)
}

fn remove_explorer_shell_assoc() -> Result<(), String> {
    cleanup_legacy_folder_assoc()?;
    cleanup_open_assoc(DIR_SUBKEY, DIR_SHELL_SUBKEY, DIR_OPEN_SUBKEY)?;
    cleanup_open_assoc(DRIVE_SUBKEY, DRIVE_SHELL_SUBKEY, DRIVE_OPEN_SUBKEY)
}

/// Do not re-import the old class backup over a newer, unrelated custom
/// handler the user has selected since installing Win-Lite.
fn should_restore_explorer_backup(shell: &str, open: &str) -> Result<bool, String> {
    Ok(!reg_key_exists(open)? && reg_read_sz(shell, None)?.is_none())
}

fn backup_hkcu_key_if_clean(subkey: &str, dest_file: &Path) {
    if dest_file.exists() {
        if let Ok(bytes) = fs::read(dest_file) {
            if reg_file_is_poisoned(&bytes) {
                let _ = fs::remove_file(dest_file);
            } else {
                return;
            }
        } else {
            return;
        }
    }
    let tmp_file = dest_file.with_extension("reg.tmp");
    let _ = fs::remove_file(&tmp_file);
    let full = format!(r"HKCU\{subkey}");
    let status = Command::new("reg.exe")
        .args(["export", &full, &tmp_file.to_string_lossy(), "/y"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status();
    if status.is_ok_and(|s| s.success()) && tmp_file.is_file() {
        let clean = fs::read(&tmp_file)
            .map(|bytes| !reg_file_is_poisoned(&bytes))
            .unwrap_or(false);
        if clean {
            let _ = fs::rename(&tmp_file, dest_file);
        } else {
            let _ = fs::remove_file(&tmp_file);
        }
    } else {
        let _ = fs::remove_file(&tmp_file);
    }
}

fn restore_hkcu_backup_if_clean(src_file: &Path) {
    if !src_file.exists() {
        return;
    }
    let Ok(bytes) = fs::read(src_file) else {
        return;
    };
    if reg_file_is_poisoned(&bytes) {
        return;
    }
    let _ = Command::new("reg.exe")
        .args(["import", &src_file.to_string_lossy()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status();
}

fn known_folder_path(folder_id: &GUID) -> Option<PathBuf> {
    unsafe {
        let raw: PWSTR = SHGetKnownFolderPath(folder_id, KF_FLAG_DEFAULT, None).ok()?;
        let s = raw.to_string().ok();
        CoTaskMemFree(Some(raw.as_ptr() as *const _));
        s.map(PathBuf::from)
    }
}

fn create_shortcut(
    lnk_path: &Path,
    target_exe: &Path,
    args: Option<&str>,
    work_dir: &Path,
    desc: &str,
    icon_path: &Path,
) -> Result<(), String> {
    if let Some(parent) = lnk_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed creating shortcut dir {}: {e}", parent.display()))?;
    }
    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let should_uninit = hr.is_ok();
        let res = (|| -> Result<(), String> {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("CoCreateInstance(ShellLink) failed: {e}"))?;
            let target_w = to_wide(&target_exe.to_string_lossy());
            link.SetPath(PCWSTR(target_w.as_ptr()))
                .map_err(|e| format!("IShellLinkW::SetPath failed: {e}"))?;
            if let Some(a) = args {
                let args_w = to_wide(a);
                link.SetArguments(PCWSTR(args_w.as_ptr()))
                    .map_err(|e| format!("IShellLinkW::SetArguments failed: {e}"))?;
            }
            let dir_w = to_wide(&work_dir.to_string_lossy());
            link.SetWorkingDirectory(PCWSTR(dir_w.as_ptr()))
                .map_err(|e| format!("IShellLinkW::SetWorkingDirectory failed: {e}"))?;
            let desc_w = to_wide(desc);
            link.SetDescription(PCWSTR(desc_w.as_ptr()))
                .map_err(|e| format!("IShellLinkW::SetDescription failed: {e}"))?;
            let icon_w = to_wide(&icon_path.to_string_lossy());
            link.SetIconLocation(PCWSTR(icon_w.as_ptr()), 0)
                .map_err(|e| format!("IShellLinkW::SetIconLocation failed: {e}"))?;
            let pf: IPersistFile = link
                .cast()
                .map_err(|e| format!("cast(IPersistFile) failed: {e}"))?;
            let lnk_w = to_wide(&lnk_path.to_string_lossy());
            pf.Save(PCWSTR(lnk_w.as_ptr()), true)
                .map_err(|e| format!("IPersistFile::Save failed for {}: {e}", lnk_path.display()))?;
            Ok(())
        })();
        if should_uninit {
            CoUninitialize();
        }
        res
    }
}

fn notify_shell_assoc_changed() {
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST | SHCNF_FLUSH, None, None);
    }
}

pub fn shell_launch(exe: &Path, args: Option<&str>) {
    if !exe.is_file() {
        return;
    }
    let verb_w = to_wide("open");
    let exe_w = to_wide(&exe.to_string_lossy());
    let args_w = args.map(to_wide);
    let args_ptr = args_w
        .as_ref()
        .map(|v| PCWSTR(v.as_ptr()))
        .unwrap_or(PCWSTR::null());
    let work_w = exe
        .parent()
        .map(|d| to_wide(&d.to_string_lossy()))
        .unwrap_or_else(|| to_wide(""));
    unsafe {
        let _ = ShellExecuteW(
            HWND::default(),
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(exe_w.as_ptr()),
            args_ptr,
            PCWSTR(work_w.as_ptr()),
            SW_SHOWNORMAL,
        );
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension("exe.tmp");
    if fs::write(&tmp, bytes).is_ok() && fs::rename(&tmp, path).is_ok() {
        return Ok(());
    }
    let _ = fs::remove_file(&tmp);
    fs::write(path, bytes).map_err(|e| format!("failed writing {}: {e}", path.display()))
}

pub fn run_install(
    opts: &InstallOptions,
    on_progress: &mut dyn FnMut(f32, &str),
) -> Result<InstallSummary, String> {
    on_progress(0.05, "Verifying bundled Win-Lite binaries...");
    let files = load_payload_files()?;

    on_progress(0.15, "Stopping any running Win-Lite processes...");
    stop_winlite_processes();

    on_progress(0.25, "Preparing install folder & HKCU backups...");
    let bin_dir = opts.install_dir.join("bin");
    let backup_dir = opts.install_dir.join("backup");
    fs::create_dir_all(&bin_dir)
        .map_err(|e| format!("failed creating {}: {e}", bin_dir.display()))?;
    fs::create_dir_all(&backup_dir)
        .map_err(|e| format!("failed creating {}: {e}", backup_dir.display()))?;
    cleanup_legacy_folder_assoc()?;
    let legacy_folder_bak = backup_dir.join("hkcu_folder.reg");
    if legacy_folder_bak.exists() {
        if fs::read(&legacy_folder_bak)
            .map(|b| reg_file_is_poisoned(&b))
            .unwrap_or(false)
        {
            let _ = fs::remove_file(&legacy_folder_bak);
        }
    }
    backup_hkcu_key_if_clean(SEARCH_SUBKEY, &backup_dir.join("hkcu_search.reg"));
    backup_hkcu_key_if_clean(
        r"Software\Classes\Directory",
        &backup_dir.join("hkcu_directory.reg"),
    );
    backup_hkcu_key_if_clean(
        r"Software\Classes\Drive",
        &backup_dir.join("hkcu_drive.reg"),
    );

    on_progress(0.45, "Extracting Win-Lite executables...");
    let mut total_bytes = 0usize;
    for f in &files {
        let dest = bin_dir.join(&f.name);
        write_atomic(&dest, &f.data)?;
        total_bytes += f.data.len();
    }

    on_progress(0.60, "Installing uninstaller...");
    let uninstaller_path = opts.install_dir.join("WinLite-Uninstall.exe");
    if let Ok(cur_exe) = std::env::current_exe() {
        let same = fs::canonicalize(&cur_exe)
            .ok()
            .zip(fs::canonicalize(&uninstaller_path).ok())
            .map(|(a, b)| a == b)
            .unwrap_or(false);
        if !same {
            let _ = fs::copy(&cur_exe, &uninstaller_path);
        }
    }

    on_progress(0.72, "Applying HKCU shell integration...");
    let qs_exe = bin_dir.join("quicksearch.exe");
    let re_exe = bin_dir.join("rust-explorer.exe");
    let tb_exe = bin_dir.join("rust-taskbar.exe");
    let st_exe = bin_dir.join("win-lite-settings.exe");

    if opts.install_quicksearch {
        let qs_str = qs_exe.to_string_lossy();
        for key in [DIR_QS_SUBKEY, BG_QS_SUBKEY] {
            let cmd_key = format!(r"{key}\command");
            reg_set_sz(key, None, "Search with QuickSearch")?;
            reg_set_sz(key, Some("Icon"), &format!("\"{qs_str}\",0"))?;
            reg_set_sz(&cmd_key, None, &format!("\"{qs_str}\" --dir \"%V\""))?;
        }
        let _ = reg_set_dword(SEARCH_SUBKEY, "BingSearchEnabled", 0);
        let _ = reg_set_dword(SEARCH_SUBKEY, "CortanaConsent", 0);
        let _ = reg_set_dword(SEARCH_SUBKEY, "IsDynamicSearchBoxEnabled", 0);
        let _ = reg_set_dword(SEARCH_SUBKEY, "SearchboxTaskbarMode", 0);
        let _ = reg_set_dword(SEARCH_SUBKEY, "SearchboxTaskbarModeCache", 0);
        let _ = reg_set_dword(ADV_SUBKEY, "TaskbarDa", 0);
        let _ = reg_set_dword(EXPLORER_POLICY_SUBKEY, "DisableSearchBoxSuggestions", 1);
        if opts.start_with_windows {
            reg_set_sz(RUN_SUBKEY, Some("QuickSearch"), &format!("\"{qs_str}\""))?;
        } else {
            reg_delete_value(RUN_SUBKEY, "QuickSearch");
        }
    } else {
        reg_delete_value(RUN_SUBKEY, "QuickSearch");
        reg_delete_tree(DIR_QS_SUBKEY);
        reg_delete_tree(BG_QS_SUBKEY);
    }

    if opts.install_explorer {
        let re_str = re_exe.to_string_lossy();
        let cmd = format!("\"{re_str}\" \"%1\"");
        // Scope to physical `Directory` and `Drive` only — never hijack `Folder`, which also
        // handles virtual shell namespaces like Control Panel (`::{26EE0668-...}`).
        reg_set_sz(DIR_SHELL_SUBKEY, None, "open")?;
        let dir_cmd_key = format!(r"{DIR_OPEN_SUBKEY}\command");
        reg_set_sz(&dir_cmd_key, None, &cmd)?;
        reg_delete_value(&dir_cmd_key, "DelegateExecute");

        reg_set_sz(DRIVE_SHELL_SUBKEY, None, "open")?;
        let drive_cmd_key = format!(r"{DRIVE_OPEN_SUBKEY}\command");
        reg_set_sz(&drive_cmd_key, None, &cmd)?;
        reg_delete_value(&drive_cmd_key, "DelegateExecute");
    } else {
        remove_explorer_shell_assoc()?;
    }

    if opts.install_taskbar && opts.start_with_windows {
        let tb_str = tb_exe.to_string_lossy();
        reg_set_sz(RUN_SUBKEY, Some("RustTaskbar"), &format!("\"{tb_str}\""))?;
    } else {
        reg_delete_value(RUN_SUBKEY, "RustTaskbar");
    }

    on_progress(0.84, "Creating Start Menu & shortcuts...");
    if let Some(programs) = known_folder_path(&FOLDERID_Programs) {
        let sm_dir = programs.join("Win-Lite");
        let _ = fs::create_dir_all(&sm_dir);
        if opts.install_quicksearch {
            let _ = create_shortcut(
                &sm_dir.join("QuickSearch.lnk"),
                &qs_exe,
                None,
                &bin_dir,
                "QuickSearch & Rust Start Menu",
                &qs_exe,
            );
        }
        if opts.install_explorer {
            let _ = create_shortcut(
                &sm_dir.join("Rust Explorer.lnk"),
                &re_exe,
                None,
                &bin_dir,
                "Rust Explorer - Lightweight File Explorer",
                &re_exe,
            );
        }
        if opts.install_taskbar {
            let _ = create_shortcut(
                &sm_dir.join("Rust Taskbar.lnk"),
                &tb_exe,
                None,
                &bin_dir,
                "Rust Taskbar - Lightweight Windows Taskbar",
                &tb_exe,
            );
        }
        let _ = create_shortcut(
            &sm_dir.join("Win-Lite Settings.lnk"),
            &st_exe,
            None,
            &bin_dir,
            "Win-Lite Suite Settings & Theme Creator",
            &st_exe,
        );
        if uninstaller_path.is_file() {
            let dir_str = opts.install_dir.to_string_lossy();
            let dir_arg = dir_str.trim_end_matches('\\');
            let uninst_args = format!("--uninstall --dir=\"{dir_arg}\"");
            let _ = create_shortcut(
                &sm_dir.join("Uninstall Win-Lite.lnk"),
                &uninstaller_path,
                Some(&uninst_args),
                &opts.install_dir,
                "Uninstall Win-Lite and restore Windows defaults",
                &uninstaller_path,
            );
        }
    }

    if let Some(startup) = known_folder_path(&FOLDERID_Startup) {
        if opts.install_quicksearch && opts.start_with_windows {
            let _ = create_shortcut(
                &startup.join("QuickSearch.lnk"),
                &qs_exe,
                None,
                &bin_dir,
                "QuickSearch & Rust Start Menu",
                &qs_exe,
            );
        } else {
            let _ = fs::remove_file(startup.join("QuickSearch.lnk"));
        }
        if opts.install_taskbar && opts.start_with_windows {
            let _ = create_shortcut(
                &startup.join("Rust Taskbar.lnk"),
                &tb_exe,
                None,
                &bin_dir,
                "Rust Taskbar - Lightweight Windows Taskbar",
                &tb_exe,
            );
        } else {
            let _ = fs::remove_file(startup.join("Rust Taskbar.lnk"));
        }
    }

    if opts.create_desktop_shortcut {
        if let Some(desktop) = known_folder_path(&FOLDERID_Desktop) {
            if opts.install_explorer {
                let _ = create_shortcut(
                    &desktop.join("Rust Explorer.lnk"),
                    &re_exe,
                    None,
                    &bin_dir,
                    "Rust Explorer - Lightweight File Explorer",
                    &re_exe,
                );
            }
            let _ = create_shortcut(
                &desktop.join("Win-Lite Settings.lnk"),
                &st_exe,
                None,
                &bin_dir,
                "Win-Lite Suite Settings & Theme Creator",
                &st_exe,
            );
        }
    }

    notify_shell_assoc_changed();

    on_progress(0.92, "Registering in Installed Apps...");
    let version = env!("CARGO_PKG_VERSION");
    let uninst_str = uninstaller_path.to_string_lossy();
    let dir_str = opts.install_dir.to_string_lossy();
    let dir_arg = dir_str.trim_end_matches('\\');
    let est_kb = (total_bytes / 1024).max(1) as u32;
    reg_set_sz(UNINSTALL_SUBKEY, Some("DisplayName"), "Win-Lite")?;
    reg_set_sz(UNINSTALL_SUBKEY, Some("DisplayVersion"), version)?;
    reg_set_sz(UNINSTALL_SUBKEY, Some("Publisher"), "Win-Lite")?;
    reg_set_sz(
        UNINSTALL_SUBKEY,
        Some("InstallLocation"),
        &dir_str,
    )?;
    reg_set_sz(
        UNINSTALL_SUBKEY,
        Some("DisplayIcon"),
        &format!("\"{}\",0", st_exe.to_string_lossy()),
    )?;
    reg_set_sz(
        UNINSTALL_SUBKEY,
        Some("UninstallString"),
        &format!("\"{uninst_str}\" --uninstall --dir=\"{dir_arg}\""),
    )?;
    reg_set_sz(
        UNINSTALL_SUBKEY,
        Some("QuietUninstallString"),
        &format!("\"{uninst_str}\" --uninstall --silent --dir=\"{dir_arg}\""),
    )?;
    let _ = reg_set_dword(UNINSTALL_SUBKEY, "NoModify", 1);
    let _ = reg_set_dword(UNINSTALL_SUBKEY, "NoRepair", 1);
    let _ = reg_set_dword(UNINSTALL_SUBKEY, "EstimatedSize", est_kb);

    win_lite_core::i18n::save_language_setting(&opts.language);
    win_lite_core::i18n::broadcast_language_changed();

    if opts.launch_after_install {
        on_progress(0.97, "Launching Win-Lite suite...");
        if opts.install_quicksearch {
            shell_launch(&qs_exe, None);
        }
        if opts.install_taskbar {
            shell_launch(&tb_exe, None);
        }
        shell_launch(&st_exe, None);
    }

    on_progress(1.0, "Win-Lite installed cleanly!");
    Ok(InstallSummary {
        bin_dir,
        total_bytes,
        files_written: files.len(),
    })
}

/// Uninstalls Win-Lite and restores HKCU Windows defaults. Returns `true` if the running
/// executable resides inside `opts.install_dir` and should be self-deleted on exit.
pub fn run_uninstall(
    opts: &InstallOptions,
    on_progress: &mut dyn FnMut(f32, &str),
) -> Result<bool, String> {
    let bin_dir = opts.install_dir.join("bin");
    let backup_dir = opts.install_dir.join("backup");

    on_progress(0.10, "Stopping Win-Lite processes...");
    delete_scheduled_task("QuickSearchAutoStart");
    stop_winlite_processes();

    on_progress(0.25, "Restoring native Windows taskbar...");
    let tb_exe = bin_dir.join("rust-taskbar.exe");
    if tb_exe.is_file() {
        if let Ok(mut child) = Command::new(&tb_exe)
            .arg("--restore-native")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
        {
            let deadline = Instant::now() + Duration::from_secs(4);
            while Instant::now() < deadline {
                if let Ok(Some(_)) = child.try_wait() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(80));
            }
            let _ = child.kill();
        }
    }

    on_progress(0.45, "Restoring HKCU Explorer & Search defaults...");
    reg_delete_value(RUN_SUBKEY, "QuickSearch");
    reg_delete_value(RUN_SUBKEY, "RustTaskbar");
    reg_delete_tree(DIR_QS_SUBKEY);
    reg_delete_tree(BG_QS_SUBKEY);
    remove_explorer_shell_assoc()?;
    reg_delete_value(EXPLORER_POLICY_SUBKEY, "DisableSearchBoxSuggestions");
    reg_delete_value(SEARCH_SUBKEY, "IsDynamicSearchBoxEnabled");
    reg_delete_value(SEARCH_SUBKEY, "SearchboxTaskbarMode");
    reg_delete_value(SEARCH_SUBKEY, "SearchboxTaskbarModeCache");

    restore_hkcu_backup_if_clean(&backup_dir.join("hkcu_search.reg"));
    if should_restore_explorer_backup(DIR_SHELL_SUBKEY, DIR_OPEN_SUBKEY)? {
        restore_hkcu_backup_if_clean(&backup_dir.join("hkcu_directory.reg"));
    }
    if should_restore_explorer_backup(DRIVE_SHELL_SUBKEY, DRIVE_OPEN_SUBKEY)? {
        restore_hkcu_backup_if_clean(&backup_dir.join("hkcu_drive.reg"));
    }
    // Safety belt: never leave any `rust-explorer` or poisoned `Folder\shell\open` entry behind
    // even if a backup existed on disk.
    remove_explorer_shell_assoc()?;
    notify_shell_assoc_changed();

    on_progress(0.65, "Removing Start Menu & Desktop shortcuts...");
    if let Some(programs) = known_folder_path(&FOLDERID_Programs) {
        let _ = fs::remove_dir_all(programs.join("Win-Lite"));
        for lnk in ["QuickSearch.lnk", "Rust Explorer.lnk", "Rust Taskbar.lnk"] {
            let _ = fs::remove_file(programs.join(lnk));
        }
    }
    if let Some(startup) = known_folder_path(&FOLDERID_Startup) {
        for lnk in ["QuickSearch.lnk", "Rust Taskbar.lnk"] {
            let _ = fs::remove_file(startup.join(lnk));
        }
    }
    if let Some(desktop) = known_folder_path(&FOLDERID_Desktop) {
        for lnk in ["Rust Explorer.lnk", "Win-Lite Settings.lnk"] {
            let _ = fs::remove_file(desktop.join(lnk));
        }
    }

    on_progress(0.80, "Removing Installed Apps registration...");
    reg_delete_tree(UNINSTALL_SUBKEY);

    on_progress(0.92, "Removing installed binaries...");
    if bin_dir.exists() {
        let _ = fs::remove_dir_all(&bin_dir);
    }
    if opts.remove_user_data {
        for fname in USER_CONFIG_FILES {
            let _ = fs::remove_file(opts.install_dir.join(fname));
        }
        if backup_dir.exists() {
            let _ = fs::remove_dir_all(&backup_dir);
        }
    }

    let needs_self_delete = std::env::current_exe()
        .ok()
        .and_then(|exe| {
            let exe_c = fs::canonicalize(exe).ok()?;
            let dir_c = fs::canonicalize(&opts.install_dir).ok()?;
            Some(exe_c.starts_with(dir_c))
        })
        .unwrap_or(false);

    on_progress(1.0, "Win-Lite removed and Windows defaults restored.");
    Ok(needs_self_delete)
}

/// Schedules deferred deletion of the running uninstaller binary and empty install directory.
pub fn schedule_self_delete(install_dir: &Path) {
    let Ok(self_exe) = std::env::current_exe() else {
        return;
    };
    let cmd = format!(
        "ping 127.0.0.1 -n 2 >nul & del /F /Q \"{}\" & rmdir /Q \"{}\"",
        self_exe.to_string_lossy(),
        install_dir.to_string_lossy()
    );
    let _ = Command::new("cmd.exe")
        .args(["/C", &cmd])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}


#[cfg(test)]
mod association_integration_tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    // These fixtures are deliberately outside Software\Classes. No installed
    // ProgIDs, Explorer settings, or Win-Lite process are changed during tests.
    struct RegistryFixture {
        root: String,
    }

    impl RegistryFixture {
        fn new() -> Self {
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let root = format!(
                r"Software\WinLiteAssociationTests\fixture-{}-{nonce}",
                std::process::id()
            );
            assert!(!reg_key_exists(&root).unwrap());
            let fixture = Self { root };
            reg_set_sz(&fixture.root, Some("Fixture"), "Win-Lite test only").unwrap();
            fixture
        }

        fn class_paths(&self, name: &str) -> (String, String, String) {
            let root = format!(r"{}\{name}", self.root);
            let shell = format!(r"{root}\shell");
            let open = format!(r"{shell}\open");
            (root, shell, open)
        }

        fn finish(self) {
            let path = self.root.clone();
            drop(self);
            assert!(!reg_key_exists(&path).unwrap(), "test fixture remained");
        }
    }

    impl Drop for RegistryFixture {
        fn drop(&mut self) {
            // Only the uniquely named fixture subtree is removed, even if a
            // test assertion panics. Never delete the shared parent.
            reg_delete_tree(&self.root);
            if reg_key_exists(&self.root).unwrap_or(true) {
                reg_delete_fallback(&self.root, false);
            }
        }
    }

    #[test]
    fn native_uninstall_removes_all_five_broken_associations() {
        let fixture = RegistryFixture::new();
        let broken = r#""C:\WinLiteTestFixture\rust-explorer.exe" "%1""#;
        let unrelated = r#""C:\WinLiteTestFixture\ThirdParty.exe" "%1""#;
        for name in ["Folder", "Directory", "Drive"] {
            let (root, shell, open) = fixture.class_paths(name);
            let command = format!(r"{open}\command");
            let other = format!(r"{shell}\ThirdPartyVerb\command");
            reg_set_sz(&command, None, broken).unwrap();
            reg_set_sz(&other, None, unrelated).unwrap();
            reg_set_sz(&shell, Some("UnrelatedSetting"), "keep").unwrap();
            if name == "Folder" {
                reg_set_sz(&command, Some("DelegateExecute"), "").unwrap();
            } else {
                reg_set_sz(&shell, None, "open").unwrap();
                assert_eq!(reg_read_sz(&shell, None).unwrap().as_deref(), Some("open"));
            }
            assert!(reg_key_exists(&open).unwrap());
            assert_eq!(
                reg_read_sz(&command, None).unwrap().as_deref(),
                Some(broken)
            );

            cleanup_open_assoc(&root, &shell, &open).unwrap();

            assert!(!reg_key_exists(&open).unwrap(), "{name} open tree remained");
            assert_eq!(
                reg_read_sz(&shell, None).unwrap(),
                None,
                "{name} default remained"
            );
            assert_eq!(
                reg_read_sz(&other, None).unwrap().as_deref(),
                Some(unrelated)
            );
            assert_eq!(
                reg_read_sz(&shell, Some("UnrelatedSetting"))
                    .unwrap()
                    .as_deref(),
                Some("keep")
            );
        }

        // Preserve a complete unrelated Open registration as well as sibling
        // verbs, and do not restore an older association backup over it.
        let (root, shell, open) = fixture.class_paths("CurrentThirdParty");
        let command = format!(r"{open}\command");
        reg_set_sz(&shell, None, "open").unwrap();
        reg_set_sz(&command, None, unrelated).unwrap();
        cleanup_open_assoc(&root, &shell, &open).unwrap();
        assert!(reg_key_exists(&open).unwrap());
        assert_eq!(reg_read_sz(&shell, None).unwrap().as_deref(), Some("open"));
        assert_eq!(
            reg_read_sz(&command, None).unwrap().as_deref(),
            Some(unrelated)
        );
        assert!(!should_restore_explorer_backup(&shell, &open).unwrap());
        fixture.finish();
    }

    #[test]
    fn native_post_backup_cleanup_removes_dangling_open_default() {
        let fixture = RegistryFixture::new();
        let (root, shell, open) = fixture.class_paths("Directory");
        let command = format!(r"{open}\command");
        // The old post-import cleanup would only examine a Win-Lite command,
        // not an orphaned default that a previously accepted backup imprints.
        reg_set_sz(&shell, None, "open").unwrap();
        reg_set_sz(
            &command,
            None,
            r#""C:\WinLiteTestFixture\rust-explorer.exe" "%1""#,
        )
        .unwrap();
        cleanup_open_assoc(&root, &shell, &open).unwrap();
        assert!(!reg_key_exists(&open).unwrap());
        assert!(should_restore_explorer_backup(&shell, &open).unwrap());

        struct TempBackup(PathBuf);
        impl Drop for TempBackup {
            fn drop(&mut self) {
                let _ = fs::remove_file(&self.0);
            }
        }
        let path = std::env::temp_dir().join(format!(
            "win-lite-association-test-{}.reg",
            fixture.root.rsplit('\\').next().unwrap()
        ));
        assert!(!path.exists());
        let text = format!(
            "Windows Registry Editor Version 5.00\r\n\r\n[HKEY_CURRENT_USER\\{shell}]\r\n@=\"open\"\r\n\"FromBackup\"=\"keep\"\r\n"
        );
        let bytes = [0xFEFFu16]
            .into_iter()
            .chain(text.encode_utf16())
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>();
        use std::io::Write;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        let backup = TempBackup(path);
        file.write_all(&bytes).unwrap();
        drop(file);
        restore_hkcu_backup_if_clean(&backup.0);
        assert_eq!(reg_read_sz(&shell, None).unwrap().as_deref(), Some("open"));
        assert!(!reg_key_exists(&open).unwrap());
        assert!(
            !reg_read_sz(&command, None)
                .unwrap()
                .as_deref()
                .is_some_and(crate::reg_safety::is_winlite_explorer_command),
            "old post-import command-only predicate would unexpectedly have cleaned this state"
        );

        cleanup_open_assoc(&root, &shell, &open).unwrap();

        assert_eq!(reg_read_sz(&shell, None).unwrap(), None);
        assert!(!reg_key_exists(&open).unwrap());
        assert_eq!(
            reg_read_sz(&shell, Some("FromBackup")).unwrap().as_deref(),
            Some("keep")
        );
        // Running the same final cleanup again must be harmless.
        cleanup_open_assoc(&root, &shell, &open).unwrap();
        assert_eq!(
            reg_read_sz(&shell, Some("FromBackup")).unwrap().as_deref(),
            Some("keep")
        );
        fixture.finish();
    }

    #[test]
    fn native_reg_exe_fallback_deletes_only_the_requested_value_or_tree() {
        let fixture = RegistryFixture::new();
        let (_, shell, open) = fixture.class_paths("Drive");
        let command = format!(r"{open}\command");
        let sibling = format!(r"{shell}\OtherVerb\command");
        reg_set_sz(&shell, None, "open").unwrap();
        reg_set_sz(&shell, Some("UnrelatedSetting"), "keep").unwrap();
        reg_set_sz(&command, None, "rust-explorer.exe").unwrap();
        reg_set_sz(&sibling, None, "ThirdParty.exe").unwrap();

        reg_delete_fallback(&shell, true);
        assert_eq!(reg_read_sz(&shell, None).unwrap(), None);
        assert!(reg_key_exists(&open).unwrap());
        reg_delete_fallback(&open, false);
        assert!(!reg_key_exists(&open).unwrap());
        assert_eq!(
            reg_read_sz(&sibling, None).unwrap().as_deref(),
            Some("ThirdParty.exe")
        );
        assert_eq!(
            reg_read_sz(&shell, Some("UnrelatedSetting"))
                .unwrap()
                .as_deref(),
            Some("keep")
        );
        fixture.finish();
    }
}
