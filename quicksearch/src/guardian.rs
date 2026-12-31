use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use win_lite_core::guardian::{resume_pid, snapshot_processes, suspend_new, terminate_pid};

static SUSPENDED_PIDS: Mutex<Option<HashSet<u32>>> = Mutex::new(None);

/// Executable names for Windows Search across Windows 11 (`SearchHost.exe`) and
/// Windows 10 (`SearchApp.exe` on 2004–22H2, `SearchUI.exe` on 1809–1909).
const SEARCH_HOST_EXES: &[&str] = &["searchhost.exe", "searchapp.exe", "searchui.exe"];

#[inline]
pub fn is_search_host_exe(exe_lower: &str) -> bool {
    SEARCH_HOST_EXES.contains(&exe_lower)
}

/// Suspends Windows Search (`SearchHost.exe` / `SearchApp.exe` / `SearchUI.exe`), terminates its
/// `msedgewebview2.exe` child tree, and trims its working set to reclaim RAM without triggering
/// Windows' automatic process respawn.
///
/// Leaves `StartMenuExperienceHost.exe` running: Explorer's "Pin to Start" menu code refers to
/// it, so a right-click on an app shortcut could wait for it forever.
pub fn enforce() -> (usize, usize) {
    let procs = snapshot_processes();
    let mut parent_map: HashMap<u32, u32> = HashMap::with_capacity(procs.len());
    let mut search_pids: HashSet<u32> = HashSet::new();

    for p in &procs {
        parent_map.insert(p.pid, p.parent_pid);
        if is_search_host_exe(&p.exe_lower) {
            search_pids.insert(p.pid);
        }
    }

    let mut killed_webview_count = 0usize;

    let mut tracked_guard = SUSPENDED_PIDS.lock();
    let tracked = tracked_guard.get_or_insert_with(HashSet::new);

    // 1. Freeze the search host BEFORE terminating WebView2 children so it cannot immediately
    //    respawn child renderers.
    let suspended_count = suspend_new(tracked, &search_pids);

    // 2. Kill every msedgewebview2.exe whose ancestor chain includes a Windows Search host.
    if !search_pids.is_empty() {
        for p in &procs {
            if p.exe_lower != "msedgewebview2.exe" {
                continue;
            }
            if is_descendant_of(p.pid, &search_pids, &parent_map) && terminate_pid(p.pid) {
                killed_webview_count += 1;
            }
        }
    }

    (suspended_count, killed_webview_count)
}

/// Resumes any suspended Windows Search host, and a `StartMenuExperienceHost.exe` that an older
/// version suspended.
pub fn resume_all() {
    let procs = snapshot_processes();
    let mut target_pids: HashSet<u32> = {
        let mut guard = SUSPENDED_PIDS.lock();
        guard.take().unwrap_or_default()
    };
    for p in procs {
        if is_search_host_exe(&p.exe_lower) || p.exe_lower == "startmenuexperiencehost.exe" {
            target_pids.insert(p.pid);
        }
    }

    for pid in target_pids {
        let _ = resume_pid(pid);
    }
}

fn is_descendant_of(
    mut pid: u32,
    roots: &HashSet<u32>,
    parent_map: &HashMap<u32, u32>,
) -> bool {
    for _ in 0..8 {
        let Some(&ppid) = parent_map.get(&pid) else {
            return false;
        };
        if ppid == 0 || ppid == pid {
            return false;
        }
        if roots.contains(&ppid) {
            return true;
        }
        pid = ppid;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_win10_and_win11_search_hosts() {
        assert!(is_search_host_exe("searchhost.exe"));
        assert!(is_search_host_exe("searchapp.exe"));
        assert!(is_search_host_exe("searchui.exe"));
        assert!(!is_search_host_exe("explorer.exe"));
    }
}
