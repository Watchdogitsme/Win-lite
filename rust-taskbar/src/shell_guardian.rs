use parking_lot::Mutex;
use std::collections::HashSet;
use win_lite_core::guardian::{resume_pid_fully, snapshot_processes, suspend_new};

static SUSPENDED_PIDS: Mutex<Option<HashSet<u32>>> = Mutex::new(None);

fn find_pids(targets: &[&str]) -> HashSet<u32> {
    snapshot_processes()
        .into_iter()
        .filter(|p| targets.iter().any(|t| p.exe_lower == *t))
        .map(|p| p.pid)
        .collect()
}

/// Suspends heavy UWP shell hosts (`widgets.exe` / `widgetservice.exe`, and optionally
/// `shellexperiencehost.exe`) and trims their working sets without triggering Windows respawn.
pub fn enforce(freeze_widgets: bool, freeze_shell_experience: bool) -> usize {
    let mut targets: Vec<&str> = Vec::new();
    if freeze_widgets {
        targets.push("widgets.exe");
        targets.push("widgetservice.exe");
    }
    if freeze_shell_experience {
        targets.push("shellexperiencehost.exe");
    }
    if targets.is_empty() {
        return 0;
    }

    let pids = find_pids(&targets);
    if pids.is_empty() {
        return 0;
    }

    let mut tracked_guard = SUSPENDED_PIDS.lock();
    let tracked = tracked_guard.get_or_insert_with(HashSet::new);
    suspend_new(tracked, &pids)
}

/// Resumes any suspended shell host processes cleanly on exit or restore-native.
///
/// Resumes each process fully, because older versions suspended again on every pass. Holds the
/// tracking lock until done, so an `enforce` pass that is already running cannot suspend a host
/// in between.
pub fn resume_all() {
    let mut guard = SUSPENDED_PIDS.lock();
    let mut target_pids: HashSet<u32> = guard.take().unwrap_or_default();
    for pid in find_pids(&["widgets.exe", "widgetservice.exe", "shellexperiencehost.exe"]) {
        target_pids.insert(pid);
    }
    for pid in target_pids {
        let _ = resume_pid_fully(pid);
    }
    drop(guard);
}
