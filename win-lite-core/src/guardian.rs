//! Shared process snapshot & `ntdll` suspend/resume/trim primitives for Win-Lite guardians.

use crate::win_util::to_wide;
use std::collections::HashSet;
use std::mem::{size_of, zeroed};
use windows::core::{PCSTR, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, Thread32First, Thread32Next,
    PROCESSENTRY32W, TH32CS_SNAPPROCESS, TH32CS_SNAPTHREAD, THREADENTRY32,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Threading::{
    OpenProcess, OpenThread, ResumeThread, SetProcessWorkingSetSize, TerminateProcess,
    PROCESS_SET_QUOTA, PROCESS_SUSPEND_RESUME, PROCESS_TERMINATE, THREAD_SUSPEND_RESUME,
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

/// Most `ResumeThread` calls made per thread by [`resume_pid_fully`], so a thread that keeps being
/// suspended by someone else cannot keep the loop running.
const MAX_RESUMES_PER_THREAD: u32 = 1024;

/// Resumes every thread of `pid` until its suspend count reaches zero.
///
/// `NtSuspendProcess` adds one to the suspend count of every thread, and older guardians called
/// it on every pass, so a single `NtResumeProcess` can leave a process frozen. Returns `true` when
/// at least one thread of the process was found and opened.
pub fn resume_pid_fully(pid: u32) -> bool {
    let mut any = false;
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) else {
            return false;
        };
        let mut te: THREADENTRY32 = zeroed();
        te.dwSize = size_of::<THREADENTRY32>() as u32;
        if Thread32First(snap, &mut te).is_ok() {
            loop {
                if te.th32OwnerProcessID == pid {
                    if let Ok(hthread) = OpenThread(THREAD_SUSPEND_RESUME, false, te.th32ThreadID) {
                        any = true;
                        for _ in 0..MAX_RESUMES_PER_THREAD {
                            // ResumeThread returns the previous suspend count, or u32::MAX on
                            // failure. A previous count of 0 or 1 means the thread now runs.
                            let prev = ResumeThread(hthread);
                            if prev == u32::MAX || prev <= 1 {
                                break;
                            }
                        }
                        let _ = CloseHandle(hthread);
                    }
                }
                if Thread32Next(snap, &mut te).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    any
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

    /// Starts a child that exits on its own after about two seconds.
    fn spawn_short_lived() -> std::process::Child {
        Command::new("ping")
            .args(["-n", "3", "127.0.0.1"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap()
    }

    /// Waits up to `limit` for `child` to exit, then kills it if it is still running.
    fn exits_within(child: &mut std::process::Child, limit: Duration) -> bool {
        let start = Instant::now();
        let mut exited = false;
        while !exited && start.elapsed() < limit {
            std::thread::sleep(Duration::from_millis(50));
            exited = child.try_wait().unwrap().is_some();
        }
        let _ = child.kill();
        let _ = child.wait();
        exited
    }

    #[test]
    fn one_resume_undoes_repeated_guardian_passes() {
        let mut child = spawn_short_lived();
        let pids = HashSet::from([child.id()]);
        let mut tracked = HashSet::new();
        assert_eq!(suspend_new(&mut tracked, &pids), 1);
        assert_eq!(suspend_new(&mut tracked, &pids), 0);
        assert_eq!(tracked, pids);

        // Unsuspended, ping would have exited by now.
        std::thread::sleep(Duration::from_secs(4));
        let still_running = child.try_wait().unwrap().is_none();
        if !still_running {
            let _ = child.wait();
        }
        assert!(still_running, "suspend_new did not suspend the process");

        resume_pid(child.id());
        assert!(
            exits_within(&mut child, Duration::from_secs(8)),
            "the process is still suspended"
        );
    }

    #[test]
    fn full_resume_undoes_stacked_suspends() {
        let mut child = spawn_short_lived();
        assert!(suspend_and_trim_pid(child.id()));
        assert!(suspend_and_trim_pid(child.id()));
        assert!(suspend_and_trim_pid(child.id()));
        assert!(resume_pid_fully(child.id()));
        assert!(
            exits_within(&mut child, Duration::from_secs(8)),
            "the process is still suspended"
        );
    }

    #[test]
    fn exited_processes_are_forgotten() {
        let mut tracked = HashSet::from([u32::MAX]);
        suspend_new(&mut tracked, &HashSet::new());
        assert!(tracked.is_empty());
    }
}
