//! Shared process snapshot & `ntdll` suspend/resume/trim primitives for Win-Lite guardians.

use crate::win_util::to_wide;
use std::collections::HashSet;
use std::mem::{size_of, zeroed};
use windows::core::{PCSTR, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Threading::{
    OpenProcess, SetProcessWorkingSetSize, TerminateProcess, PROCESS_SET_QUOTA,
    PROCESS_SUSPEND_RESUME, PROCESS_TERMINATE,
};

type NtSuspendFn = unsafe extern "system" fn(HANDLE) -> i32;

#[derive(Clone, Debug)]
pub struct ProcInfo {
    pub pid: u32,
    pub parent_pid: u32,
    pub exe_lower: String,
}

pub fn snapshot_processes() -> Vec<ProcInfo> {
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return out;
        };
        let mut pe: PROCESSENTRY32W = zeroed();
        pe.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snap, &mut pe).is_ok() {
            loop {
                let nul = pe
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(pe.szExeFile.len());
                let exe_lower = String::from_utf16_lossy(&pe.szExeFile[..nul]).to_ascii_lowercase();
                out.push(ProcInfo {
                    pid: pe.th32ProcessID,
                    parent_pid: pe.th32ParentProcessID,
                    exe_lower,
                });
                if Process32NextW(snap, &mut pe).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    out
}

unsafe fn get_nt_proc(name: &[u8]) -> Option<NtSuspendFn> {
    let ntdll_w = to_wide("ntdll.dll");
    let hmod = GetModuleHandleW(PCWSTR(ntdll_w.as_ptr())).ok()?;
    let addr = GetProcAddress(hmod, PCSTR(name.as_ptr()))?;
    Some(std::mem::transmute::<_, NtSuspendFn>(addr))
}

pub fn suspend_and_trim_pid(pid: u32) -> bool {
    unsafe {
        let Some(nt_suspend) = get_nt_proc(b"NtSuspendProcess\0") else {
            return false;
        };
        let Ok(hproc) = OpenProcess(PROCESS_SUSPEND_RESUME | PROCESS_SET_QUOTA, false, pid) else {
            return false;
        };
        let status = nt_suspend(hproc);
        let _ = SetProcessWorkingSetSize(hproc, usize::MAX, usize::MAX);
        let _ = CloseHandle(hproc);
        status == 0
    }
}

pub fn resume_pid(pid: u32) -> bool {
    unsafe {
        let Some(nt_resume) = get_nt_proc(b"NtResumeProcess\0") else {
            return false;
        };
        let Ok(hproc) = OpenProcess(PROCESS_SUSPEND_RESUME, false, pid) else {
            return false;
        };
        let status = nt_resume(hproc);
        let _ = CloseHandle(hproc);
        status == 0
    }
}

pub fn terminate_pid(pid: u32) -> bool {
    unsafe {
        let Ok(hproc) = OpenProcess(PROCESS_TERMINATE, false, pid) else {
            return false;
        };
        let ok = TerminateProcess(hproc, 0).is_ok();
        let _ = CloseHandle(hproc);
        ok
    }
}

/// Suspends the processes in `pids` that are not in `tracked` yet and records them there.
///
/// Suspend counts add up, so suspending the same process on every guardian pass would leave it
/// frozen after a single resume.
pub fn suspend_new(tracked: &mut HashSet<u32>, pids: &HashSet<u32>) -> usize {
    tracked.retain(|pid| pids.contains(pid));
    let mut count = 0usize;
    for &pid in pids {
        if !tracked.contains(&pid) && suspend_and_trim_pid(pid) {
            tracked.insert(pid);
            count += 1;
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    #[test]
    fn one_resume_undoes_repeated_guardian_passes() {
        let mut child = Command::new("ping")
            .args(["-n", "2", "127.0.0.1"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let pids = HashSet::from([child.id()]);
        let mut tracked = HashSet::new();
        suspend_new(&mut tracked, &pids);
        suspend_new(&mut tracked, &pids);
        assert_eq!(tracked, pids);
        resume_pid(child.id());

        let start = Instant::now();
        let mut exited = false;
        while !exited && start.elapsed() < Duration::from_secs(8) {
            std::thread::sleep(Duration::from_millis(50));
            exited = child.try_wait().unwrap().is_some();
        }
        let _ = child.kill();
        let _ = child.wait();
        assert!(exited, "the process is still suspended");
    }

    #[test]
    fn exited_processes_are_forgotten() {
        let mut tracked = HashSet::from([u32::MAX]);
        suspend_new(&mut tracked, &HashSet::new());
        assert!(tracked.is_empty());
    }
}
