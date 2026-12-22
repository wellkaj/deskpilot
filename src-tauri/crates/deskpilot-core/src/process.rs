//! Process listing and safe termination.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use sysinfo::{Pid, ProcessesToUpdate, System};

/// Windows processes that must never be terminated from the UI: killing them
/// bug-checks or shuts down the session.
pub const PROTECTED_NAMES: &[&str] = &[
    "system",
    "idle",
    "system idle process",
    "smss.exe",
    "csrss.exe",
    "wininit.exe",
    "services.exe",
    "lsass.exe",
    "winlogon.exe",
    "svchost.exe",
    "dwm.exe",
    "fontdrvhost.exe",
    "memory compression",
    "registry",
    "logonui.exe",
    "msmpeng.exe",
    "secure system",
];

/// Processes that are allowed but get an extra warning in the UI.
pub const WARN_NAMES: &[&str] = &["explorer.exe", "dwm.exe"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessInfo {
    pub pid: u32,
    pub ppid: Option<u32>,
    pub name: String,
    pub exe: Option<String>,
    /// Percent of CPU. May exceed 100 on multi-core machines (sum across cores).
    pub cpu: f32,
    /// Resident memory in bytes.
    pub memory: u64,
    pub status: String,
    /// Start time as unix seconds, if available.
    pub start_time: Option<u64>,
    /// True when the UI must refuse to kill this process.
    pub protected: bool,
    /// True when killing should show an additional warning.
    pub warn: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum ProcessKillOutcome {
    /// The process exited or the termination signal was accepted.
    Terminated,
    /// A graceful close was requested (WM_CLOSE) and the process is expected to exit.
    CloseRequested,
}

#[derive(Debug, thiserror::Error, Serialize)]
#[serde(tag = "code", content = "message")]
pub enum ProcessError {
    #[error("process not found")]
    NotFound,
    #[error("refusing to terminate protected process: {0}")]
    Protected(String),
    #[error("refusing to terminate DeskPilot itself")]
    SelfProcess,
    #[error("permission denied: run DeskPilot as administrator to terminate this process")]
    AccessDenied,
    #[error("failed to terminate process: {0}")]
    Failed(String),
}

fn normalize_name(name: &str) -> String {
    name.trim().to_ascii_lowercase()
}

pub fn is_protected(name: &str, pid: u32) -> bool {
    if pid == 0 || pid == 4 {
        return true;
    }
    let n = normalize_name(name);
    // Match with or without the .exe suffix.
    let bare = n.strip_suffix(".exe").unwrap_or(&n);
    PROTECTED_NAMES
        .iter()
        .any(|p| *p == n || p.strip_suffix(".exe").unwrap_or(p) == bare)
}

pub fn is_warn(name: &str) -> bool {
    let n = normalize_name(name);
    WARN_NAMES.iter().any(|w| *w == n)
}

/// Snapshot of all processes with CPU/memory usage.
pub struct ProcessMonitor {
    sys: System,
    first_refresh: bool,
}

impl ProcessMonitor {
    pub fn new() -> Self {
        let mut sys = System::new().expect("failed to initialise sysinfo");
        let _ = sys.refresh_processes(ProcessesToUpdate::All, true);
        Self {
            sys,
            first_refresh: true,
        }
    }

    /// Refresh and return the process list sorted by memory descending.
    pub fn list(&mut self) -> Vec<ProcessInfo> {
        let _ = self.sys.refresh_processes(ProcessesToUpdate::All, true);
        let mut out: Vec<ProcessInfo> = self
            .sys
            .processes()
            .iter()
            .map(|(pid, proc_)| {
                let name = proc_.name().to_string_lossy().into_owned();
                let pid_u = pid.as_u32();
                ProcessInfo {
                    pid: pid_u,
                    ppid: proc_.parent().map(|p| p.as_u32()),
                    protected: is_protected(&name, pid_u),
                    warn: is_warn(&name),
                    name,
                    exe: proc_.exe().map(|p| p.to_string_lossy().into_owned()),
                    cpu: proc_.cpu_usage(),
                    memory: proc_.memory(),
                    status: format!("{:?}", proc_.status()),
                    start_time: Some(proc_.start_time()),
                }
            })
            .collect();
        if self.first_refresh {
            // CPU usage needs two refreshes; report 0 on the very first list
            // rather than a bogus cumulative number.
            for p in &mut out {
                p.cpu = 0.0;
            }
            self.first_refresh = false;
        }
        out.sort_by_key(|p| std::cmp::Reverse(p.memory));
        out
    }

    pub fn get(&self, pid: u32) -> Option<&sysinfo::Process> {
        self.sys.process(Pid::from_u32(pid))
    }
}

impl Default for ProcessMonitor {
    fn default() -> Self {
        Self::new()
    }
}

/// Sanitise a requested termination and perform it.
///
/// `self_pid` is the current process id (never killable).
/// `graceful`: request a window close first (let apps prompt to save); if no
/// window was found or the caller forces, terminate the process directly.
pub fn kill_process(
    monitor: &mut ProcessMonitor,
    pid: u32,
    self_pid: u32,
    graceful: bool,
) -> Result<ProcessKillOutcome, ProcessError> {
    if pid == self_pid {
        return Err(ProcessError::SelfProcess);
    }

    // Refresh the single process so we validate against fresh data.
    let _ = monitor
        .sys
        .refresh_processes(ProcessesToUpdate::Some(&[Pid::from_u32(pid)]), false);
    let (name, protected) = match monitor.sys.process(Pid::from_u32(pid)) {
        Some(p) => {
            let name = p.name().to_string_lossy().into_owned();
            let protected = is_protected(&name, pid);
            (name, protected)
        }
        None => return Err(ProcessError::NotFound),
    };
    if protected {
        return Err(ProcessError::Protected(name));
    }

    #[cfg(windows)]
    {
        if graceful && request_close_windows_for_pid(pid) {
            return Ok(ProcessKillOutcome::CloseRequested);
        }
        terminate_pid(pid)
    }

    #[cfg(not(windows))]
    {
        let _ = graceful;
        match monitor.sys.process(Pid::from_u32(pid)) {
            Some(p) => {
                if p.kill() {
                    Ok(ProcessKillOutcome::Terminated)
                } else {
                    Err(ProcessError::AccessDenied)
                }
            }
            None => Err(ProcessError::NotFound),
        }
    }
}

#[cfg(windows)]
fn terminate_pid(pid: u32) -> Result<ProcessKillOutcome, ProcessError> {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};

    unsafe {
        let handle: HANDLE = match OpenProcess(PROCESS_TERMINATE, false, pid) {
            Ok(h) => h,
            Err(_) => return Err(ProcessError::AccessDenied),
        };
        let result = TerminateProcess(handle, 1);
        let _ = CloseHandle(handle);
        match result {
            Ok(()) => Ok(ProcessKillOutcome::Terminated),
            Err(_) => Err(ProcessError::Failed("TerminateProcess failed".into())),
        }
    }
}

/// Post WM_CLOSE to all top-level visible windows owned by `pid`.
/// Returns true if at least one window was found and posted.
#[cfg(windows)]
fn request_close_windows_for_pid(pid: u32) -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE,
    };

    struct Ctx {
        target_pid: u32,
        posted: AtomicBool,
    }

    use windows::core::BOOL;
    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let mut win_pid = 0u32;
        unsafe {
            let ctx = &*(lparam.0 as *const Ctx);
            GetWindowThreadProcessId(hwnd, Some(&mut win_pid));
            if win_pid == ctx.target_pid
                && IsWindowVisible(hwnd).as_bool()
                && PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)).is_ok()
            {
                ctx.posted.store(true, Ordering::SeqCst);
            }
        }
        // Continue enumerating.
        BOOL(1)
    }

    let ctx = Ctx {
        target_pid: pid,
        posted: AtomicBool::new(false),
    };
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&ctx as *const Ctx as isize));
    }
    ctx.posted.load(Ordering::SeqCst)
}

/// Best-effort export of the current process list as CSV.
pub fn export_csv(processes: &[ProcessInfo]) -> String {
    let mut out = String::from("pid,ppid,name,exe,cpu,memory_bytes,status,start_time\n");
    for p in processes {
        let exe = p.exe.as_deref().unwrap_or("").replace('"', "\"\"");
        let name = p.name.replace('"', "\"\"");
        out.push_str(&format!(
            "{},{},\"{}\",\"{}\",{:.2},{},{},{}\n",
            p.pid,
            p.ppid.map(|v| v.to_string()).unwrap_or_default(),
            name,
            exe,
            p.cpu,
            p.memory,
            p.status,
            p.start_time.map(|v| v.to_string()).unwrap_or_default(),
        ));
    }
    out
}

#[allow(dead_code)]
fn _assert_pathbuf_used(_: PathBuf) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protected_detection() {
        assert!(is_protected("System", 4));
        assert!(is_protected("csrss.exe", 1234));
        assert!(is_protected("lsass", 1234));
        assert!(is_protected("anything", 0));
        assert!(!is_protected("notepad.exe", 1234));
        assert!(!is_protected("chrome.exe", 1234));
    }

    #[test]
    fn monitor_lists_self_and_refuses_self_kill() {
        let mut m = ProcessMonitor::new();
        let procs = m.list();
        assert!(!procs.is_empty());
        let me = std::process::id();
        assert!(procs.iter().any(|p| p.pid == me));
        let err = kill_process(&mut m, me, me, true).unwrap_err();
        assert!(matches!(err, ProcessError::SelfProcess));
    }

    #[test]
    fn kill_protected_is_refused() {
        let mut m = ProcessMonitor::new();
        let _ = m.list();
        // PID 4 (System) is protected on Windows and present; on other
        // platforms just check a bogus name mapping through is_protected.
        if cfg!(windows) {
            let err = kill_process(&mut m, 4, std::process::id(), false).unwrap_err();
            assert!(matches!(
                err,
                ProcessError::Protected(_) | ProcessError::NotFound
            ));
        }
    }

    #[test]
    fn csv_export_has_header_and_rows() {
        let mut m = ProcessMonitor::new();
        let list = m.list();
        let csv = export_csv(&list);
        assert!(csv.starts_with("pid,ppid,name"));
        assert!(csv.lines().count() >= 2);
    }
}
